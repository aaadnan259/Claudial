//! Scanner robustness tests: files changing under the scanner, many projects, and the heatmap
//! across time zones, daylight-saving changes, and a dataset with known answers.
//! Mirrors rust/src/data/logs_robustness.rs and macos/Tests/UsageCoreTests/ScannerRobustnessTests.swift.

use super::logs::Scanner;
use super::now;
use chrono::{Datelike, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;

struct TempDir(PathBuf);

impl TempDir {
    fn new() -> TempDir {
        static N: AtomicUsize = AtomicUsize::new(0);
        let p = std::env::temp_dir().join(format!(
            "cuw-linux-robust-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        ));
        let _ = fs::remove_dir_all(&p);
        fs::create_dir_all(&p).unwrap();
        TempDir(p)
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn iso(t: f64) -> String {
    Utc.timestamp_millis_opt((t * 1000.0).round() as i64)
        .unwrap()
        .format("%Y-%m-%dT%H:%M:%S%.3fZ")
        .to_string()
}

fn line(id: &str, tokens: u64, t: f64) -> String {
    format!(
        r#"{{"timestamp":"{}","requestId":"r-{id}","sessionId":"s1","message":{{"id":"m-{id}","usage":{{"input_tokens":{tokens}}}}}}}"#,
        iso(t)
    ) + "\n"
}

fn write(p: &Path, text: &str) {
    fs::write(p, text).unwrap();
}

fn write_atomically(p: &Path, text: &str) {
    let tmp = p.with_extension("tmp");
    fs::write(&tmp, text).unwrap();
    fs::rename(&tmp, p).unwrap();
}

fn append(p: &Path, data: &[u8]) {
    fs::OpenOptions::new().append(true).open(p).unwrap().write_all(data).unwrap();
}

fn total(sc: &Scanner) -> f64 {
    sc.events.values().map(|e| e.1).sum()
}

fn tz(name: &str) -> Tz {
    name.parse().unwrap()
}

fn date(z: &Tz, month: u32, day: u32, hour: u32, minute: u32) -> f64 {
    z.with_ymd_and_hms(2026, month, day, hour, minute, 0)
        .earliest()
        .unwrap()
        .timestamp() as f64
}

fn add(sc: &mut Scanner, id: &str, t: f64, tokens: f64) {
    sc.events.insert((id.into(), "r".into()), (t, tokens, String::new()));
}

#[test]
fn truncated_file_is_read_again_and_its_half_line_dropped() {
    let d = TempDir::new();
    let p = d.0.join("a.jsonl");
    let t = now();
    let half: String = line("half", 1000, t).chars().take(60).collect();
    write(&p, &(line("1", 1, t) + &line("2", 2, t) + &half));
    let mut sc = Scanner::default();
    sc.scan(&d.0);
    assert_eq!(total(&sc), 3.0);
    write(&p, &line("3", 4, t));
    sc.scan(&d.0);
    assert_eq!(total(&sc), 7.0);
    sc.scan(&d.0);
    assert_eq!(sc.events.len(), 3);
}

#[test]
fn replaced_by_a_longer_file_is_read_from_the_start() {
    let d = TempDir::new();
    let p = d.0.join("a.jsonl");
    let t = now();
    write(&p, &line("1", 1, t));
    let mut sc = Scanner::default();
    sc.scan(&d.0);
    write_atomically(&p, &(line("2", 2, t) + &line("3", 4, t) + &line("1", 1, t)));
    sc.scan(&d.0);
    assert_eq!(total(&sc), 7.0);
    assert_eq!(sc.events.len(), 3);
}

#[test]
fn deleted_file_keeps_what_was_counted_and_a_new_one_is_read() {
    let d = TempDir::new();
    let p = d.0.join("a.jsonl");
    write(&p, &line("1", 1, now()));
    let mut sc = Scanner::default();
    sc.scan(&d.0);
    fs::remove_file(&p).unwrap();
    sc.scan(&d.0);
    assert_eq!(total(&sc), 1.0);
    write(&p, &line("2", 2, now()));
    sc.scan(&d.0);
    assert_eq!(total(&sc), 3.0);
}

#[test]
fn scanning_while_another_thread_writes() {
    let d = TempDir::new();
    let p = d.0.join("a.jsonl");
    write(&p, "");
    let (t, count) = (now(), 600usize);
    let text: Vec<u8> = (0..count)
        .map(|i| line(&i.to_string(), 1, t))
        .collect::<String>()
        .into_bytes();
    let (halfway_tx, halfway_rx) = mpsc::channel::<()>();
    let (scanned_tx, scanned_rx) = mpsc::channel::<()>();
    let (done_tx, done_rx) = mpsc::channel::<()>();
    let wp = p.clone();
    let writer = std::thread::spawn(move || {
        let (mut at, mut step, mut paused) = (0usize, 0usize, false);
        while at < text.len() {
            step += 1;
            let n = (1 + (step * 97) % 400).min(text.len() - at);
            append(&wp, &text[at..at + n]);
            at += n;
            if at >= text.len() / 2 && !paused {
                paused = true;
                halfway_tx.send(()).unwrap();
                let _ = scanned_rx.recv_timeout(std::time::Duration::from_secs(20));
            }
            if step % 8 == 0 {
                std::thread::sleep(std::time::Duration::from_micros(500));
            }
        }
        done_tx.send(()).unwrap();
    });
    let mut sc = Scanner::default();
    let (mut seen, mut saw_partial, mut released) = (0usize, false, false);
    loop {
        let stop = done_rx.try_recv().is_ok();
        let waiting = released || halfway_rx.try_recv().is_ok();
        sc.scan(&d.0);
        if waiting && !released {
            saw_partial = !sc.events.is_empty() && sc.events.len() < count;
            released = true;
            scanned_tx.send(()).unwrap();
        }
        assert!(sc.events.len() >= seen);
        seen = sc.events.len();
        if stop {
            break;
        }
    }
    writer.join().unwrap();
    sc.scan(&d.0);
    assert_eq!(sc.events.len(), count);
    assert_eq!(total(&sc), count as f64);
    assert!(saw_partial);
}

#[test]
fn many_projects_nested_folders_and_copied_history() {
    let d = TempDir::new();
    let t = now();
    let shared = line("shared", 1_000_000, t);
    for p in 0..200 {
        let proj = d.0.join(format!("home-me-project-{p}"));
        let sub = proj.join("session").join("subagents");
        fs::create_dir_all(&sub).unwrap();
        write(&proj.join("one.jsonl"), &(line(&format!("{p}-a"), 1, t) + &shared));
        write(&proj.join("two.jsonl"), &line(&format!("{p}-b"), 10, t));
        write(&sub.join("agent.jsonl"), &line(&format!("{p}-c"), 100, t));
        write(&proj.join("notes.json"), &line(&format!("{p}-ignored"), 5000, t));
    }
    let mut sc = Scanner::default();
    sc.scan(&d.0);
    assert_eq!(sc.events.len(), 200 * 3 + 1);
    assert_eq!(total(&sc), (200 * 111 + 1_000_000) as f64);
    sc.scan(&d.0);
    assert_eq!(total(&sc), (200 * 111 + 1_000_000) as f64);
}

#[test]
fn day_and_hour_follow_the_time_zone() {
    let utc = tz("UTC");
    let mut sc = Scanner::default();
    add(&mut sc, "a", date(&utc, 3, 1, 23, 30), 5.0);
    let at = date(&utc, 3, 2, 12, 0);
    for (zone, day, hour) in [
        ("UTC", 5, 23),
        ("Asia/Kathmandu", 6, 5),
        ("America/Los_Angeles", 5, 15),
        ("Pacific/Kiritimati", 5, 13),
    ] {
        let st = sc.compute_in(at, &tz(zone));
        assert_eq!(st.weeks[0].heat[day][hour], 5.0, "{zone}");
        assert_eq!(st.today, if day == 6 { 5.0 } else { 0.0 }, "{zone}");
    }
}

#[test]
fn midnight_splits_days() {
    let z = tz("Europe/Berlin");
    let midnight = date(&z, 6, 15, 0, 0);
    let mut sc = Scanner::default();
    add(&mut sc, "before", midnight - 0.001, 1.0);
    add(&mut sc, "at", midnight, 2.0);
    let st = sc.compute_in(midnight + 3600.0, &z);
    assert_eq!(st.weeks[0].heat[5][23], 1.0);
    assert_eq!(st.weeks[0].heat[6][0], 2.0);
    assert_eq!(st.today, 2.0);
    assert_eq!(st.week, 3.0);
}

#[test]
fn daylight_saving_changes() {
    let z = tz("America/New_York");
    let mut sc = Scanner::default();
    let before = date(&z, 3, 8, 1, 30);
    add(&mut sc, "a", before, 1.0);
    add(&mut sc, "b", before + 3600.0, 2.0);
    let st = sc.compute_in(date(&z, 3, 10, 12, 0), &z);
    assert_eq!(st.weeks[0].heat[4][1], 1.0);
    assert_eq!(st.weeks[0].heat[4][2], 0.0);
    assert_eq!(st.weeks[0].heat[4][3], 2.0);
    assert_eq!(st.weeks[0].day_dates[4], "Sun Mar 8");
    sc.events.clear();
    let first = date(&z, 11, 1, 0, 30) + 3600.0;
    add(&mut sc, "c", first, 4.0);
    add(&mut sc, "d", first + 3600.0, 8.0);
    add(&mut sc, "e", date(&z, 10, 31, 23, 30), 16.0);
    add(&mut sc, "f", date(&z, 11, 2, 0, 30), 32.0);
    let st = sc.compute_in(date(&z, 11, 3, 12, 0), &z);
    assert_eq!(st.weeks[0].heat[4][1], 12.0);
    assert_eq!(st.weeks[0].heat[3][23], 16.0);
    assert_eq!(st.weeks[0].heat[5][0], 32.0);
}

#[test]
fn daylight_saving_that_skips_midnight() {
    for (zone, month, day) in [("America/Havana", 3, 8), ("America/Santiago", 9, 6)] {
        let z = tz(zone);
        assert!(z.with_ymd_and_hms(2026, month, day, 0, 0, 0).earliest().is_none());
        let mut sc = Scanner::default();
        add(&mut sc, "before", date(&z, month, day - 1, 0, 30), 1.0);
        add(&mut sc, "after", date(&z, month, day + 1, 0, 30), 2.0);
        let st = sc.compute_in(date(&z, month, day, 12, 0), &z);
        assert_eq!(st.weeks[0].heat[5][0], 1.0, "{zone}, on the day");
        let st = sc.compute_in(date(&z, month, day + 3, 12, 0), &z);
        assert_eq!(st.weeks[0].heat[2][0], 1.0, "{zone}, later");
        assert_eq!(st.weeks[0].heat[4][0], 2.0, "{zone}, later");
    }
}

#[test]
fn four_weeks_from_files_match_a_known_dataset() {
    let d = TempDir::new();
    let z = tz("America/New_York");
    let at = date(&z, 3, 20, 22, 0);
    let today = NaiveDate::from_ymd_opt(2026, 3, 20).unwrap();
    let mut expected = vec![vec![[0f64; 24]; 7]; 4];
    let mut files = vec![String::new(); 5];
    let (mut n, mut today_count) = (0u64, 0u64);
    for ago in (0..28i64).filter(|a| a % 9 != 4) {
        let day = today - chrono::Duration::days(ago);
        for hour in [0u32, 7, 13, 21].into_iter().filter(|h| (ago + *h as i64) % 5 != 0) {
            n += 1;
            let t = date(&z, day.month(), day.day(), hour, ((n * 13) % 60) as u32);
            files[(n % 5) as usize] += &line(&n.to_string(), n, t);
            expected[(ago / 7) as usize][(6 - ago % 7) as usize][hour as usize] += n as f64;
            if ago == 0 {
                today_count += 1;
            }
        }
    }
    for (i, body) in files.into_iter().enumerate() {
        write(&d.0.join(format!("f{i}.jsonl")), &body);
    }
    let mut sc = Scanner::default();
    sc.scan_at(&d.0, at);
    let st = sc.compute_in(at, &z);
    for w in 0..4 {
        assert_eq!(st.weeks[w].heat, expected[w], "week {w}");
        let want: f64 = expected[w].iter().flat_map(|r| r.iter()).sum();
        assert_eq!(st.weeks[w].total, want, "week {w} total");
    }
    let want_today: f64 = expected[0][6].iter().sum();
    let want_week: f64 = expected[0].iter().flat_map(|r| r.iter()).sum();
    assert_eq!(st.today, want_today);
    assert_eq!(st.msgs, today_count);
    assert_eq!(st.week, want_week);
}
