//! Claude Code activity from local transcripts (~/.claude/projects/**/*.jsonl).
//! Tails only appended bytes per file, tracks Unix (dev, ino) to detect replaced files,
//! deduplicates streamed repeats by (message.id, requestId) (or content hash when both
//! are missing), and counts input + output + cache-write tokens (cache reads excluded).

use crate::config::{Store, projects_dir};
use crate::data::{now, parse_iso};
use crate::logf;
use chrono::{DateTime, Duration as CDuration, Local, NaiveDate, TimeZone, Timelike};
use serde::Deserialize;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom};
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub const WEEKS: usize = 4; // heatmap pages: this week + 3 earlier 7-day blocks
pub const KEEP_DAYS: f64 = (WEEKS * 7 + 1) as f64;
const CHUNK: usize = 4 << 20;

#[derive(Deserialize)]
struct Usage {
    input_tokens: Option<f64>,
    output_tokens: Option<f64>,
    cache_creation_input_tokens: Option<f64>,
}

#[derive(Deserialize)]
struct Msg {
    id: Option<String>,
    usage: Option<Usage>,
}

#[derive(Deserialize)]
#[allow(non_snake_case)]
struct Line {
    timestamp: Option<String>,
    requestId: Option<String>,
    sessionId: Option<String>,
    message: Option<Msg>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Week {
    pub heat: Vec<[f64; 24]>, // 7 days, oldest first
    pub day_labels: Vec<String>,
    pub day_dates: Vec<String>,
    pub label: String,
    pub total: f64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Stats {
    pub today: f64,
    pub msgs: u64,
    pub week: f64,
    pub burn: f64,
    pub active: usize,
    pub weeks: Vec<Week>, // newest first
    pub last_event: f64,
}

#[derive(Default)]
pub struct Scanner {
    offsets: HashMap<PathBuf, u64>,
    partial: HashMap<PathBuf, Vec<u8>>,
    /// (device, inode) per path so a renamed or recreated file is read from offset 0.
    ids: HashMap<PathBuf, (u64, u64)>,
    /// (message id, request id) -> (epoch, tokens, session)
    pub events: HashMap<(String, String), (f64, f64, String)>,
}

fn file_id(f: &fs::File) -> Option<(u64, u64)> {
    let md = f.metadata().ok()?;
    Some((md.dev(), md.ino()))
}

/// The first moment of a calendar day: midnight, or where the clocks skip midnight (a
/// daylight-saving change at 0:00, as in Havana or Santiago), the first time that exists.
fn day_start<Tz: TimeZone>(tz: &Tz, d: NaiveDate) -> DateTime<Tz> {
    let midnight = d.and_hms_opt(0, 0, 0).unwrap();
    (0..=96)
        .find_map(|q| tz.from_local_datetime(&(midnight + CDuration::minutes(15 * q))).earliest())
        .unwrap_or_else(|| tz.from_utc_datetime(&midnight))
}

fn walk(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = fs::read_dir(dir) else { return };
    for e in rd.flatten() {
        let p = e.path();
        match e.file_type() {
            Ok(t) if t.is_dir() => walk(&p, out),
            Ok(_) if p.extension().is_some_and(|x| x == "jsonl") => out.push(p),
            _ => {}
        }
    }
}

impl Scanner {
    pub fn scan(&mut self, root: &Path) {
        self.scan_at(root, now());
    }

    pub fn scan_at(&mut self, root: &Path, now: f64) {
        let cutoff = now - KEEP_DAYS * 86400.0;
        let mut files = Vec::new();
        walk(root, &mut files);
        let present: HashSet<&PathBuf> = files.iter().collect();
        self.offsets.retain(|p, _| present.contains(p));
        self.partial.retain(|p, _| present.contains(p));
        self.ids.retain(|p, _| present.contains(p));
        for path in files {
            let Ok(md) = fs::metadata(&path) else { continue };
            let size = md.len();
            let mtime = md
                .modified()
                .ok()
                .and_then(|m| m.duration_since(std::time::UNIX_EPOCH).ok())
                .map(|d| d.as_secs_f64())
                .unwrap_or(0.0);
            if !self.offsets.contains_key(&path) && mtime < cutoff {
                continue;
            }
            let Ok(mut f) = fs::File::open(&path) else { continue };
            let mut off = *self.offsets.get(&path).unwrap_or(&0);
            let id = file_id(&f);
            if size < off || (id.is_some() && self.ids.get(&path).is_some_and(|known| Some(*known) != id)) {
                off = 0;
                self.partial.remove(&path);
            }
            if let Some(id) = id {
                self.ids.insert(path.clone(), id);
            }
            if size == off {
                self.offsets.insert(path, off);
                continue;
            }
            if f.seek(SeekFrom::Start(off)).is_err() {
                continue;
            }
            let mut buf = self.partial.remove(&path).unwrap_or_default();
            let mut chunk = vec![0u8; CHUNK];
            loop {
                let n = match f.read(&mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                off += n as u64;
                buf.extend_from_slice(&chunk[..n]);
                if let Some(last_nl) = buf.iter().rposition(|b| *b == b'\n') {
                    let rest = buf.split_off(last_nl + 1);
                    for line in buf.split(|b| *b == b'\n') {
                        self.ingest(line);
                    }
                    buf = rest;
                }
            }
            self.offsets.insert(path.clone(), off);
            if !buf.is_empty() {
                self.partial.insert(path, buf);
            }
        }
        self.events.retain(|_, v| v.0 >= cutoff);
    }

    fn ingest(&mut self, line: &[u8]) {
        if line.len() < 10 || !line.windows(7).any(|w| w == b"\"usage\"") {
            return;
        }
        let Ok(l) = serde_json::from_slice::<Line>(line) else { return };
        let Some(m) = l.message else { return };
        let Some(u) = m.usage else { return };
        let Some(ts) = parse_iso(l.timestamp.as_deref()) else { return };
        let tokens = u.input_tokens.unwrap_or(0.0)
            + u.output_tokens.unwrap_or(0.0)
            + u.cache_creation_input_tokens.unwrap_or(0.0);
        let mut key = (m.id.unwrap_or_default(), l.requestId.unwrap_or_default());
        if key.0.is_empty() && key.1.is_empty() {
            use std::hash::{Hash, Hasher};
            let mut h = std::collections::hash_map::DefaultHasher::new();
            line.hash(&mut h);
            key.1 = format!("line:{:016x}", h.finish());
        }
        let t = ts.timestamp() as f64 + ts.timestamp_subsec_millis() as f64 / 1000.0;
        self.events.insert(key, (t, tokens, l.sessionId.unwrap_or_default()));
    }

    pub fn compute(&self, at: f64) -> Stats {
        self.compute_in(at, &Local)
    }

    pub fn compute_in<Tz: TimeZone>(&self, at: f64, tz: &Tz) -> Stats
    where
        Tz::Offset: std::fmt::Display,
    {
        let today_date = tz
            .from_utc_datetime(
                &DateTime::from_timestamp(at.floor() as i64, 0)
                    .unwrap_or_default()
                    .naive_utc(),
            )
            .date_naive();
        let nd = WEEKS * 7;
        let days: Vec<DateTime<Tz>> = (0..nd)
            .rev()
            .map(|i| day_start(tz, today_date - CDuration::days(i as i64)))
            .collect();
        let starts: Vec<f64> = days.iter().map(|d| d.timestamp() as f64).collect();
        let mut dheat = vec![[0f64; 24]; nd];
        let (mut today, mut msgs, mut week, mut burn) = (0.0, 0u64, 0.0, 0.0);
        let mut active: HashSet<&str> = HashSet::new();
        for (ts, tok, sess) in self.events.values() {
            if *ts >= starts[0] {
                let di = starts.partition_point(|s| *s <= *ts) - 1;
                let hour = tz
                    .timestamp_opt(*ts as i64, 0)
                    .single()
                    .map(|d| d.hour() as usize)
                    .unwrap_or(0);
                dheat[di][hour] += tok;
                if di >= nd - 7 {
                    week += tok;
                }
            }
            if *ts >= starts[nd - 1] {
                today += tok;
                msgs += 1;
            }
            if *ts >= at - 600.0 {
                burn += tok;
            }
            if *ts >= at - 300.0 && !sess.is_empty() {
                active.insert(sess);
            }
        }
        let mut weeks = Vec::new();
        for w in 0..WEEKS {
            let lo = nd - 7 * (w + 1);
            let blk = &days[lo..lo + 7];
            let heat = dheat[lo..lo + 7].to_vec();
            let total = heat.iter().map(|d| d.iter().sum::<f64>()).sum();
            weeks.push(Week {
                heat,
                day_labels: blk.iter().map(|d| d.format("%a").to_string()).collect(),
                day_dates: blk
                    .iter()
                    .map(|d| format!("{} {}", d.format("%a %b"), d.format("%-d")))
                    .collect(),
                label: if w == 0 {
                    "Last 7 days".into()
                } else {
                    format!(
                        "{} {} – {} {}",
                        blk[0].format("%b"),
                        blk[0].format("%-d"),
                        blk[6].format("%b"),
                        blk[6].format("%-d")
                    )
                },
                total,
            });
        }
        let last_event = self.events.values().map(|e| e.0).fold(0.0, f64::max);
        Stats {
            today,
            msgs,
            week,
            burn: burn / 10.0,
            active: active.len(),
            weeks,
            last_event,
        }
    }
}

/// Synthetic stats for `--demo` / `--snapshot` when no real logs are desired.
pub fn demo_stats(at: f64) -> Stats {
    let mut sc = Scanner::default();
    let tz = Local;
    let today_date = tz
        .from_utc_datetime(
            &DateTime::from_timestamp(at.floor() as i64, 0)
                .unwrap_or_default()
                .naive_utc(),
        )
        .date_naive();
    let mut id = 0u64;
    for ago in 0..28i64 {
        let day = today_date - CDuration::days(ago);
        let ds = day_start(&tz, day).timestamp() as f64;
        for h in [9u32, 10, 11, 14, 15, 16, 17, 20, 21] {
            let hash = ((ago as u64).wrapping_mul(31) ^ (h as u64).wrapping_mul(17)) % 11;
            if hash < 3 {
                continue;
            }
            let t = ds + h as f64 * 3600.0 + 600.0;
            if t > at {
                continue;
            }
            id += 1;
            let tok = (1200.0 + (hash as f64) * 3400.0) * if ago < 7 { 1.25 } else { 0.85 };
            sc.events.insert((format!("d{id}"), format!("r{id}")), (t, tok, "demo-1".into()));
        }
    }
    // Recent burst so tokens/min and active sessions show realistic values.
    for i in 1..=4 {
        id += 1;
        sc.events.insert(
            (format!("d{id}"), format!("r{id}")),
            (at - i as f64 * 70.0, 2800.0, "demo-1".into()),
        );
    }
    sc.compute(at)
}

/// Background thread: rescans every `logs_refresh_seconds` and publishes stats.
pub fn spawn(store: Arc<Store>, out: Arc<Mutex<Option<Stats>>>, demo: bool, on_update: Box<dyn Fn() + Send>) {
    std::thread::Builder::new()
        .name("logs".into())
        .spawn(move || {
            let mut sc = Scanner::default();
            let root = projects_dir();
            let use_demo_stats = demo && std::env::var_os("CUW_PROJECTS_DIR").is_none();
            loop {
                let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                    if use_demo_stats {
                        demo_stats(now())
                    } else {
                        sc.scan(&root);
                        sc.compute(now())
                    }
                }));
                match r {
                    Ok(s) => {
                        let changed = out.lock().unwrap().as_ref() != Some(&s);
                        *out.lock().unwrap() = Some(s);
                        if changed {
                            on_update();
                        }
                    }
                    Err(_) => logf!("WARNING log scan failed"),
                }
                std::thread::sleep(std::time::Duration::from_secs(
                    store.cfg_u64("logs_refresh_seconds").max(2),
                ));
            }
        })
        .ok();
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write;

    fn line(mid: &str, rid: &str, inp: u64, out: u64, ts: &str) -> String {
        format!(
            r#"{{"timestamp":"{ts}","requestId":"{rid}","sessionId":"s1","message":{{"id":"{mid}","usage":{{"input_tokens":{inp},"output_tokens":{out},"cache_creation_input_tokens":100,"cache_read_input_tokens":999999}}}}}}"#
        )
    }

    #[test]
    fn counts_dedupes_and_waits_for_complete_lines() {
        let dir = std::env::temp_dir().join(format!("cuw-linux-logs-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let p = dir.join("s.jsonl");
        let ts = chrono::Utc::now().to_rfc3339();
        let l1 = line("m1", "r1", 500, 100, &ts);
        let l2 = line("m1", "r1", 500, 300, &ts);
        let l3 = line("m2", "r2", 200, 50, &ts);
        let (a, b) = l3.split_at(l3.len() / 2);
        fs::write(&p, format!("{l1}\n{l2}\n{a}")).unwrap();
        let mut sc = Scanner::default();
        sc.scan(&dir);
        assert_eq!(sc.events.len(), 1);
        assert_eq!(sc.events[&("m1".into(), "r1".into())].1, 900.0);
        let mut f = fs::OpenOptions::new().append(true).open(&p).unwrap();
        writeln!(f, "{b}").unwrap();
        sc.scan(&dir);
        assert_eq!(sc.events.len(), 2);
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn lines_without_ids_do_not_collapse() {
        let dir = std::env::temp_dir().join(format!("cuw-linux-noids-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).unwrap();
        let ts = chrono::Utc::now().to_rfc3339();
        let a = format!(r#"{{"timestamp":"{ts}","message":{{"usage":{{"input_tokens":100}}}}}}"#);
        let b = format!(r#"{{"timestamp":"{ts}","message":{{"usage":{{"input_tokens":200}}}}}}"#);
        fs::write(dir.join("s.jsonl"), format!("{a}\n{b}\n{a}\n")).unwrap();
        let mut sc = Scanner::default();
        sc.scan(&dir);
        assert_eq!(sc.events.len(), 2);
        assert_eq!(sc.events.values().map(|e| e.1).sum::<f64>(), 300.0);
        let _ = fs::remove_dir_all(&dir);
    }
}
