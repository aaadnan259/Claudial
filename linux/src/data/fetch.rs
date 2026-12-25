//! Plan limits from Anthropic's (undocumented) usage endpoint, via system `curl`.
//! Strictly read-only on Claude Code's credentials (`~/.claude/.credentials.json`):
//! never refreshes or rewrites tokens, avoiding refresh-token rotation races with
//! Claude Code. Secrets travel on stdin only, never on the command line or in logs.

use super::history::History;
use super::{Window, from_ts, limit_meta, now, parse_iso};
use crate::config::{Store, claude_dir, creds_path, load_json};
use crate::logf;
use serde_json::Value;
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
/// Least time between two network polls when something asks for an early refresh.
const MIN_GAP: f64 = 20.0;
/// How often to look for a sign-in while there's none (a local file read, no request).
const SIGNIN_RECHECK: f64 = 10.0;
/// How long a rejected sign-in is held (not sent again) before one retry.
const HOLD_SECS: f64 = 1800.0;
pub const USER_AGENT: &str = "claude-usage-widget/3.0";
/// The `error` shown with status "signin" when Claude Code ended its own sign-in (it blanks
/// the tokens and writes `loginEnded`, e.g. after the sign-in's time limit): the fix is
/// `/login`, not waiting for a renewal.
pub const SIGNIN_ENDED: &str = "Sign-in ended";
/// The `error` shown when the system has no `curl`. Some distros, Ubuntu Desktop included,
/// don't ship it, and only the .deb pulls it in: waiting for the network won't help.
pub const NO_CURL: &str = "curl isn't installed";

/// True if a credentials file's `claudeAiOauth` carries Claude Code's `loginEnded` marker.
pub fn login_ended(creds: &Value) -> bool {
    match creds.get("claudeAiOauth").and_then(|o| o.get("loginEnded")) {
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Bool(b)) => *b,
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}

/// Identifies a sign-in by its tokens, so a held one is recognised and a replaced one
/// isn't. A hash kept in memory only; the tokens themselves aren't stored.
fn creds_key(oauth: &serde_json::Map<String, Value>) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    for k in ["accessToken", "refreshToken"] {
        oauth.get(k).and_then(Value::as_str).unwrap_or_default().hash(&mut h);
    }
    h.finish()
}

/// The credentials file's modified time + size, to notice Claude Code renewing or replacing it.
fn creds_stamp() -> Option<(std::time::SystemTime, u64)> {
    let md = std::fs::metadata(creds_path()).ok()?;
    Some((md.modified().ok()?, md.len()))
}

/// True for an http(s) URL whose host is this computer (127.0.0.1, localhost or [::1]),
/// with no user info. The only kind of URL `CUW_USAGE_URL` may point at.
pub fn is_loopback_url(url: &str) -> bool {
    let lower = url.trim().to_ascii_lowercase();
    let Some(rest) = lower.strip_prefix("http://").or_else(|| lower.strip_prefix("https://")) else {
        return false;
    };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or("");
    if authority.contains('@') || authority.contains('\\') {
        return false;
    }
    let host = if authority.starts_with('[') {
        match authority.find(']') {
            Some(i) => &authority[..=i],
            None => return false,
        }
    } else {
        authority.split(':').next().unwrap_or("")
    };
    let port = &authority[host.len()..];
    let port_ok = port.is_empty()
        || (port.len() > 1 && port.starts_with(':') && port[1..].bytes().all(|b| b.is_ascii_digit()));
    port_ok && matches!(host, "127.0.0.1" | "localhost" | "[::1]")
}

fn test_override(var: &str) -> Option<String> {
    let v = std::env::var(var).ok()?;
    if is_loopback_url(&v) {
        Some(v.trim().to_string())
    } else {
        logf!("WARNING {var} ignored: test overrides must point at 127.0.0.1, localhost or [::1]");
        None
    }
}

pub fn usage_url() -> String {
    test_override("CUW_USAGE_URL").unwrap_or_else(|| USAGE_URL.to_string())
}

/// Wait after a failed connection: retry quickly rather than leaving numbers grey for a full interval.
pub fn offline_retry(fails: u32) -> f64 {
    match fails {
        0 => 0.0,
        1 => 10.0,
        2 => 20.0,
        3 => 40.0,
        _ => 80.0,
    }
}

#[derive(Debug)]
pub enum FetchError {
    Http(u16),
    Connection(String),
    NoCurl,
    Unexpected(String),
}

/// PIDs of in-flight `curl` child processes. `end_in_flight()` kills them on Quit so no
/// request outlives the widget.
static IN_FLIGHT: Mutex<Vec<u32>> = Mutex::new(Vec::new());

struct InFlight(u32);

impl InFlight {
    fn new(child: &std::process::Child) -> InFlight {
        let pid = child.id();
        IN_FLIGHT.lock().unwrap().push(pid);
        InFlight(pid)
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        IN_FLIGHT.lock().unwrap().retain(|p| *p != self.0);
    }
}

/// Immediately terminates any `curl` process still running for an in-flight request.
pub fn end_in_flight() {
    if let Ok(v) = IN_FLIGHT.try_lock() {
        for &pid in v.iter() {
            unsafe {
                libc::kill(pid as libc::pid_t, libc::SIGKILL);
            }
        }
    }
}

fn curl_bin() -> &'static str {
    if std::path::Path::new("/usr/bin/curl").is_file() {
        "/usr/bin/curl"
    } else {
        "curl"
    }
}

/// Whether `curl` can be started at all.
pub fn curl_available() -> bool {
    Command::new(curl_bin())
        .arg("--version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok()
}

fn spawn_error(e: std::io::Error) -> FetchError {
    match e.kind() {
        std::io::ErrorKind::NotFound => FetchError::NoCurl,
        _ => FetchError::Connection(e.to_string()),
    }
}

pub fn http_json(url: &str, headers: &[(&str, String)]) -> Result<Value, FetchError> {
    let mut hdr: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    hdr.push(("User-Agent".into(), USER_AGENT.into()));
    hdr.push(("Accept".into(), "application/json".into()));
    // -q (must come first): ignore any ~/.curlrc, which could add redirects or a proxy.
    // No -L: redirects are never followed, so the OAuth token can never be forwarded elsewhere.
    // -H @-: headers (including Authorization) travel over stdin only, never in argv.
    let mut cmd = Command::new(curl_bin());
    cmd.args([
        "-q",
        "-sS",
        "--proto",
        "=https,http",
        "--max-time",
        "20",
        "-w",
        "\n%{http_code}",
        "-H",
        "@-",
        url,
    ])
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::piped());

    let stdin_text = hdr
        .iter()
        .map(|(k, v)| format!("{k}: {v}"))
        .collect::<Vec<_>>()
        .join("\n");

    let out = (|| {
        let mut child = cmd.spawn().map_err(spawn_error)?;
        let _in_flight = InFlight::new(&child);
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(stdin_text.as_bytes());
        }
        child.wait_with_output().map_err(|e| FetchError::Connection(e.to_string()))
    })()?;

    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().chars().take(200).collect::<String>();
        return Err(FetchError::Connection(if err.is_empty() {
            format!("curl exit {:?}", out.status.code())
        } else {
            err
        }));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (text, code) = stdout.rsplit_once('\n').unwrap_or(("", &stdout));
    let code: u16 = code.trim().parse().unwrap_or(0);
    if !(200..300).contains(&code) {
        return Err(FetchError::Http(code));
    }
    serde_json::from_str(text).map_err(|_| FetchError::Unexpected("response is not JSON".into()))
}

/// Status shown for an HTTP error from the usage endpoint.
pub fn http_status(code: u16) -> (&'static str, String) {
    match code {
        401 => ("expired", "Sign-in expired".into()),
        // 403 can also be a network/firewall block, so don't claim the sign-in expired
        403 => ("error", "Access denied (HTTP 403)".into()),
        429 => ("error", "Rate-limited, retrying".into()),
        c => ("error", format!("HTTP {c}")),
    }
}

/// Extra wait after a 429: 120 s, then doubling, capped at 15 minutes.
pub fn next_backoff(prev: u64) -> u64 {
    (prev * 2).clamp(120, 900)
}

#[derive(Clone, Debug, PartialEq)]
pub struct LimitsSnapshot {
    pub windows: BTreeMap<String, Window>,
    pub plan: Option<String>,
    pub status: String, // loading | ok | error | setup | signin | expired
    pub error: String,
    pub updated: Option<f64>,
}

/// Parsed Claude Code OAuth credentials (read-only).
#[derive(Clone, Debug)]
pub struct OAuthCreds {
    pub access_token: String,
    pub has_refresh_token: bool,
    pub expires_at_ms: Option<f64>,
    pub plan: Option<String>,
    pub key: u64,
}

impl OAuthCreds {
    pub fn is_expired(&self, at: f64) -> bool {
        self.expires_at_ms.is_some_and(|ms| ms / 1000.0 <= at)
    }
}

/// Reads `~/.claude/.credentials.json` (respecting `CUW_CREDS_PATH` and `CLAUDE_CONFIG_DIR`).
pub fn read_credentials() -> Option<OAuthCreds> {
    let val = load_json(&creds_path())?;
    let oauth = val.get("claudeAiOauth")?.as_object()?;
    let access_token = oauth
        .get("accessToken")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())?
        .to_string();
    let has_refresh_token = oauth
        .get("refreshToken")
        .and_then(Value::as_str)
        .is_some_and(|s| !s.is_empty());
    let expires_at_ms = oauth.get("expiresAt").and_then(Value::as_f64);
    let plan = oauth
        .get("subscriptionType")
        .and_then(Value::as_str)
        .filter(|s| !s.is_empty())
        .map(|s| {
            let mut c = s.chars();
            c.next()
                .map(|f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect::<String>())
                .unwrap_or_default()
        });
    Some(OAuthCreds {
        access_token,
        has_refresh_token,
        expires_at_ms,
        plan,
        key: creds_key(oauth),
    })
}

pub fn parse_usage(resp: &Value, show_models: bool) -> BTreeMap<String, Window> {
    let mut out = BTreeMap::new();
    let Value::Object(m) = resp else { return out };
    for (key, val) in m {
        let Value::Object(v) = val else { continue };
        let Some(pct) = v.get("utilization").and_then(Value::as_f64) else {
            continue;
        };
        let (title, sub, short) = if let Some((t, s, sh)) = limit_meta(key) {
            (t.to_string(), s.to_string(), sh.to_string())
        } else if let (Some(rest), true) = (key.strip_prefix("seven_day_"), show_models) {
            let name: String = rest
                .split('_')
                .map(|w| {
                    let mut c = w.chars();
                    c.next()
                        .map(|f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect::<String>())
                        .unwrap_or_default()
                })
                .collect::<Vec<_>>()
                .join(" ");
            let short: String = name.chars().take(2).collect();
            (name, "Dedicated weekly limit".into(), short)
        } else {
            continue;
        };
        let resets = parse_iso(v.get("resets_at").and_then(Value::as_str));
        out.insert(
            key.clone(),
            Window {
                title,
                sub,
                short,
                pct,
                resets,
            },
        );
    }
    out
}

pub struct LimitsFetcher {
    pub store: Arc<Store>,
    pub history: Arc<History>,
    pub demo: bool,
    pub state: Mutex<LimitsSnapshot>,
    wake: (Mutex<bool>, Condvar),
    heartbeat: AtomicU64,
    pub stopped: AtomicBool,
    backoff: AtomicU64,
    fails: AtomicU32,
    last_poll: AtomicU64,
    /// A sign-in Anthropic rejected (HTTP 401): a hash of its tokens (memory only) and
    /// until when not to send it again. Cleared when Claude Code replaces it, on user
    /// refresh, or after HOLD_SECS.
    held: Mutex<Option<(u64, f64)>>,
    t0: f64,
    pub on_update: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl LimitsFetcher {
    pub fn new(store: Arc<Store>, history: Arc<History>, demo: bool) -> LimitsFetcher {
        let mut snap = LimitsSnapshot {
            windows: BTreeMap::new(),
            plan: None,
            status: "loading".into(),
            error: String::new(),
            updated: None,
        };
        if !demo {
            let cached = history.last_windows();
            if !cached.is_empty() {
                snap.windows = cached;
                snap.status = "error".into();
                snap.error = "Starting".into();
                snap.updated = history.last_time();
            }
        }
        LimitsFetcher {
            store,
            history,
            demo,
            state: Mutex::new(snap),
            wake: (Mutex::new(false), Condvar::new()),
            heartbeat: AtomicU64::new(now().to_bits()),
            stopped: AtomicBool::new(false),
            backoff: AtomicU64::new(0),
            fails: AtomicU32::new(0),
            last_poll: AtomicU64::new(0f64.to_bits()),
            held: Mutex::new(None),
            t0: now(),
            on_update: Mutex::new(None),
        }
    }

    pub fn snapshot(&self) -> LimitsSnapshot {
        self.state.lock().unwrap().clone()
    }

    pub fn refresh_now(&self) {
        let (m, c) = &self.wake;
        *m.lock().unwrap() = true;
        c.notify_all();
    }

    /// Refresh asked for by the user (Check again, Refresh now): clears any held sign-in.
    pub fn refresh_by_user(&self) {
        if self.held.lock().unwrap().take().is_some() {
            logf!("trying the rejected sign-in again (asked for)");
        }
        self.refresh_now();
    }

    pub fn set_heartbeat(&self, t: f64) {
        self.heartbeat.store(t.to_bits(), Ordering::Relaxed);
    }

    pub fn parse(&self, resp: &Value) -> BTreeMap<String, Window> {
        parse_usage(resp, self.store.cfg_bool("show_model_limits"))
    }

    pub fn demo_windows(&self) -> BTreeMap<String, Window> {
        let base = self.t0;
        let el = if std::env::var_os("CUW_DEMO_STILL").is_some() {
            0.0
        } else {
            now() - self.t0
        };
        let scenario = std::env::var("CUW_DEMO_SCENARIO").unwrap_or_default();
        let (pct, reset) = match scenario.as_str() {
            "warn" => (80.0, base + 2.0 * 3600.0 + 50.0 * 60.0),
            "crit" => (93.0, base + 2.0 * 3600.0 + 50.0 * 60.0),
            "pending" => (64.0, base + 20.0),
            _ => ((52.0 + el / 10.0).min(100.0), base + 2.0 * 3600.0 + 50.0 * 60.0),
        };
        let mut map = BTreeMap::from([
            (
                "five_hour".to_string(),
                Window {
                    title: "Session".into(),
                    sub: "5h sliding window".into(),
                    short: "5h".into(),
                    pct,
                    resets: Some(from_ts(reset)),
                },
            ),
            (
                "seven_day".to_string(),
                Window {
                    title: "Weekly".into(),
                    sub: "All models".into(),
                    short: "Wk".into(),
                    pct: 22.0,
                    resets: Some(from_ts(base + (4.0 * 24.0 + 2.0) * 3600.0)),
                },
            ),
        ]);
        if self.store.cfg_bool("show_model_limits") {
            map.insert(
                "seven_day_sonnet".to_string(),
                Window {
                    title: "Sonnet".into(),
                    sub: "Dedicated weekly limit".into(),
                    short: "So".into(),
                    pct: 14.0,
                    resets: Some(from_ts(base + (4.0 * 24.0 + 2.0) * 3600.0)),
                },
            );
        }
        map
    }

    fn set_status(&self, status: &str, error: &str) {
        let mut s = self.state.lock().unwrap();
        s.status = status.into();
        s.error = error.into();
    }

    pub fn poll_once(&self) {
        if self.demo {
            self.last_poll.store(now().to_bits(), Ordering::Relaxed);
            if std::env::var_os("CUW_DEMO_OFFLINE").is_some() && now() - self.t0 > 25.0 {
                self.set_status("error", "Offline");
                return;
            }
            let scenario = std::env::var("CUW_DEMO_SCENARIO").unwrap_or_default();
            if scenario == "pending" && now() - self.t0 > 15.0 {
                return;
            }
            if let Some(st) = ["setup", "signin", "expired"].into_iter().find(|s| *s == scenario) {
                self.set_status(st, if st == "expired" { "Sign-in expired" } else { "" });
                return;
            }
            let w = self.demo_windows();
            let t = now();
            {
                let mut s = self.state.lock().unwrap();
                s.windows = w.clone();
                s.plan = Some("Pro".into());
                s.status = "ok".into();
                s.error.clear();
                s.updated = Some(t);
            }
            self.history.add(t, &w);
            return;
        }

        let Some(mut creds) = read_credentials() else {
            let setup = std::env::var_os("CUW_CREDS_PATH").is_none() && !claude_dir().is_dir();
            let st = if setup { "setup" } else { "signin" };
            // A sign-in Claude Code ended itself (blank tokens + loginEnded): say so.
            let ended = !setup && load_json(&creds_path()).is_some_and(|v| login_ended(&v));
            let err = if ended { SIGNIN_ENDED } else { "" };
            let changed = {
                let s = self.state.lock().unwrap();
                s.status != st || s.error != err
            };
            if changed {
                logf!(
                    "sign-in: {}",
                    if setup {
                        "none found, and no Claude Code folder"
                    } else if ended {
                        "Claude Code's sign-in ended; waiting for /login"
                    } else {
                        "none found"
                    }
                );
            }
            self.set_status(st, err);
            return;
        };

        // Read-only mode: if the access token's expiresAt is already in the past, don't
        // send a known-dead token. Watch the credentials file for Claude Code to renew it.
        if creds.is_expired(now()) {
            let prev = self.state.lock().unwrap().status.clone();
            if prev != "expired" {
                logf!("WARNING sign-in expired; not sending it (run `claude` to renew)");
            }
            self.set_status("expired", "Sign-in expired");
            return;
        }

        // Don't re-send a sign-in Anthropic already rejected until it changes, user asks, or 30 min.
        {
            let mut held = self.held.lock().unwrap();
            match *held {
                Some((k, until)) if k == creds.key && now() < until => {
                    self.set_status("expired", "Sign-in expired");
                    return;
                }
                Some((k, _)) => {
                    *held = None;
                    logf!(
                        "{}",
                        if k == creds.key {
                            "trying the rejected sign-in again (30 min passed)"
                        } else {
                            "the sign-in changed; trying it"
                        }
                    );
                }
                None => {}
            }
        }

        // Only real network requests count toward MIN_GAP so a renewed sign-in picks up fast.
        self.last_poll.store(now().to_bits(), Ordering::Relaxed);
        let url = usage_url();
        let make_headers = |tok: &str| {
            vec![
                ("Authorization", format!("Bearer {tok}")),
                ("anthropic-beta", "oauth-2025-04-20".to_string()),
            ]
        };

        let result: Result<BTreeMap<String, Window>, FetchError> = (|| {
            let mut resp = http_json(&url, &make_headers(&creds.access_token));
            // On 401, re-read credentials once in case Claude Code just renewed the file.
            if matches!(resp, Err(FetchError::Http(401)))
                && let Some(fresh) = read_credentials()
                && fresh.access_token != creds.access_token
                && !fresh.is_expired(now())
            {
                logf!("using the token Claude Code already renewed");
                creds = fresh;
                self.last_poll.store(now().to_bits(), Ordering::Relaxed);
                resp = http_json(&url, &make_headers(&creds.access_token));
            }
            let resp = resp?;
            let windows = self.parse(&resp);
            if windows.is_empty() {
                let keys: Vec<String> = match &resp {
                    Value::Object(m) => m.keys().take(12).cloned().collect(),
                    _ => vec!["not an object".into()],
                };
                return Err(FetchError::Unexpected(format!("no known usage windows (keys: {keys:?})")));
            }
            Ok(windows)
        })();

        match result {
            Ok(windows) => {
                let t = now();
                {
                    let mut s = self.state.lock().unwrap();
                    s.windows = windows.clone();
                    s.plan = creds.plan.clone();
                    s.status = "ok".into();
                    s.error.clear();
                    s.updated = Some(t);
                }
                self.history.add(t, &windows);
                self.backoff.store(0, Ordering::Relaxed);
                self.fails.store(0, Ordering::Relaxed);
            }
            Err(FetchError::Http(code)) => {
                self.fails.store(0, Ordering::Relaxed);
                logf!("WARNING usage HTTP {code}");
                let (status, error) = http_status(code);
                self.set_status(status, &error);
                if status == "expired" {
                    *self.held.lock().unwrap() = Some((creds.key, now() + HOLD_SECS));
                    logf!("holding the rejected sign-in until Claude Code replaces it, Check again, or 30 min");
                }
                if code == 429 {
                    let b = self.backoff.load(Ordering::Relaxed);
                    self.backoff.store(next_backoff(b), Ordering::Relaxed);
                }
            }
            Err(FetchError::Unexpected(e)) => {
                self.fails.store(0, Ordering::Relaxed);
                logf!("WARNING usage response: {e}");
                self.set_status("error", "Unexpected response");
            }
            Err(FetchError::Connection(e)) => {
                self.fails.fetch_add(1, Ordering::Relaxed);
                logf!("WARNING usage fetch failed: {e}");
                self.set_status("error", "Offline");
            }
            Err(FetchError::NoCurl) => {
                // Same quick retries as offline, so installing curl is picked up without a restart
                self.fails.fetch_add(1, Ordering::Relaxed);
                logf!("WARNING usage fetch failed: {NO_CURL}");
                self.set_status("error", NO_CURL);
            }
        }
    }

    pub fn next_wait(&self) -> f64 {
        if self.demo {
            return 3.0;
        }
        let interval = self.store.cfg_u64("limits_refresh_seconds").max(30) as f64;
        if matches!(self.state.lock().unwrap().status.as_str(), "setup" | "signin") {
            return SIGNIN_RECHECK.min(interval);
        }
        let quick = offline_retry(self.fails.load(Ordering::Relaxed));
        if quick > 0.0 {
            return quick.min(interval);
        }
        interval + self.backoff.load(Ordering::Relaxed) as f64
    }

    /// True if the thread has missed its schedule (a stuck call).
    pub fn overdue(&self) -> bool {
        now() - f64::from_bits(self.heartbeat.load(Ordering::Relaxed)) > self.next_wait() + 150.0
    }

    pub fn run(self: Arc<Self>) {
        loop {
            self.set_heartbeat(now());
            self.poll_once();
            self.set_heartbeat(now());
            if let Some(cb) = self.on_update.lock().unwrap().as_ref() {
                cb();
            }
            // Wait in short steps against the wall clock so suspend/resume doesn't delay polling.
            let mut deadline = now() + self.next_wait();
            let watching_creds = !self.demo
                && matches!(
                    self.state.lock().unwrap().status.as_str(),
                    "expired" | "signin" | "setup"
                );
            let mut stamp = if watching_creds { creds_stamp() } else { None };
            let (m, c) = &self.wake;
            let mut woke = m.lock().unwrap();
            while now() < deadline && !self.stopped.load(Ordering::Relaxed) {
                if watching_creds {
                    let cur = creds_stamp();
                    if cur != stamp {
                        stamp = cur;
                        logf!("credentials file changed; checking the sign-in again");
                        let earliest = f64::from_bits(self.last_poll.load(Ordering::Relaxed)) + MIN_GAP;
                        deadline = deadline.min(earliest.max(now()));
                    }
                }
                if *woke {
                    *woke = false;
                    if self.backoff.load(Ordering::Relaxed) == 0 {
                        let gap = if self.demo { 1.0 } else { MIN_GAP };
                        let earliest = f64::from_bits(self.last_poll.load(Ordering::Relaxed)) + gap;
                        deadline = deadline.min(earliest.max(now()));
                        continue;
                    }
                }
                let step = (deadline - now()).clamp(0.05, 5.0);
                woke = c.wait_timeout(woke, Duration::from_secs_f64(step)).unwrap().0;
            }
            *woke = false;
            drop(woke);
            if self.stopped.load(Ordering::Relaxed) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn quitting_ends_a_request_in_flight() {
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/usage", srv.local_addr().unwrap());
        let hold = std::thread::spawn(move || {
            let c = srv.accept();
            std::thread::sleep(std::time::Duration::from_secs(25));
            drop(c);
        });
        let t0 = std::time::Instant::now();
        let req = std::thread::spawn(move || http_json(&url, &[]));
        while IN_FLIGHT.lock().unwrap().is_empty() && t0.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!IN_FLIGHT.lock().unwrap().is_empty(), "curl never started");
        std::thread::sleep(std::time::Duration::from_millis(200));
        end_in_flight();
        let r = req.join().unwrap();
        assert!(matches!(r, Err(FetchError::Connection(_))));
        assert!(t0.elapsed().as_secs() < 8);
        assert!(IN_FLIGHT.lock().unwrap().is_empty());
        drop(hold);
    }

    #[test]
    fn a_missing_curl_is_not_reported_as_offline() {
        let e = Command::new("claudial-no-such-program").spawn().unwrap_err();
        assert!(matches!(spawn_error(e), FetchError::NoCurl));
        let e = std::io::Error::from(std::io::ErrorKind::PermissionDenied);
        assert!(matches!(spawn_error(e), FetchError::Connection(_)));
    }

    #[test]
    fn curl_never_follows_redirects() {
        use std::io::{Read, Write};
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = srv.local_addr().unwrap();
        let url = format!("http://{addr}/usage");
        let t = std::thread::spawn(move || {
            if let Ok((mut s, _)) = srv.accept() {
                let mut buf = [0u8; 1024];
                let _ = s.read(&mut buf);
                let resp = format!("HTTP/1.1 302 Found\r\nLocation: http://{addr}/other\r\nContent-Length: 0\r\n\r\n");
                let _ = s.write_all(resp.as_bytes());
            }
        });
        let r = http_json(&url, &[("Authorization", "Bearer secret".into())]);
        let _ = t.join();
        assert!(matches!(r, Err(FetchError::Http(302))), "expected 302 without following redirect, got {r:?}");
    }

    fn fetcher() -> LimitsFetcher {
        LimitsFetcher::new(Arc::new(Store::for_tests()), Arc::new(History::new(vec![], false)), true)
    }

    #[test]
    fn a_replaced_sign_in_is_not_held() {
        let o = |at: &str, rt: &str| match json!({"accessToken": at, "refreshToken": rt, "expiresAt": 1}) {
            Value::Object(m) => m,
            _ => unreachable!(),
        };
        assert_eq!(creds_key(&o("a", "r")), creds_key(&o("a", "r")));
        assert_ne!(creds_key(&o("a", "r")), creds_key(&o("b", "r")));
        assert_ne!(creds_key(&o("a", "r")), creds_key(&o("a", "s")));
        let f = fetcher();
        *f.held.lock().unwrap() = Some((1, now() + HOLD_SECS));
        f.refresh_by_user();
        assert!(f.held.lock().unwrap().is_none());
    }

    #[test]
    fn login_ended_marker() {
        let c = |v: Value| json!({"claudeAiOauth": {"accessToken": "", "refreshToken": "", "loginEnded": v}});
        assert!(login_ended(&c(json!("time_limit"))));
        assert!(login_ended(&c(json!(true))));
        assert!(!login_ended(&c(json!(""))));
        assert!(!login_ended(&c(json!(false))));
        assert!(!login_ended(&c(Value::Null)));
        assert!(!login_ended(&json!({"claudeAiOauth": {"accessToken": ""}})));
    }

    #[test]
    fn rechecks_soon_while_signed_out() {
        let f = LimitsFetcher::new(Arc::new(Store::for_tests()), Arc::new(History::new(vec![], false)), false);
        let normal = f.next_wait();
        assert!(normal >= 30.0);
        for st in ["setup", "signin"] {
            f.set_status(st, "");
            assert_eq!(f.next_wait(), SIGNIN_RECHECK, "{st}");
        }
        f.set_status("expired", "Sign-in expired");
        assert_eq!(f.next_wait(), normal);
    }

    #[test]
    fn test_overrides_only_accept_loopback() {
        for ok in [
            "http://127.0.0.1:8765/usage",
            "https://localhost/x",
            "HTTP://LOCALHOST:1/",
            "http://[::1]:9/token",
            "http://127.0.0.1",
        ] {
            assert!(is_loopback_url(ok), "{ok}");
        }
        for bad in [
            "https://api.anthropic.com/api/oauth/usage",
            "http://127.0.0.1.evil.com/",
            "http://localhost.evil.com/",
            "http://evil.com/?h=127.0.0.1",
            "http://127.0.0.1@evil.com/",
            "http://user:pw@localhost/",
            "http://evil.com#@127.0.0.1",
            "http://127.0.0.1:80x/",
            "http://127.0.0.1:/",
            "http://[::1].evil.com/",
            "http://127.0.0.2/",
            "ftp://127.0.0.1/",
            "file:///etc/passwd",
            "127.0.0.1:8765",
            "",
            "http://localhost\\@evil.com/",
            "http://[::1/",
            "http://localhost:1@\u{301}evil.com/",
        ] {
            assert!(!is_loopback_url(bad), "{bad}");
        }
    }

    #[test]
    fn parse_known_windows_and_model_limits() {
        let f = fetcher();
        let w = f.parse(&json!({
            "five_hour": {"utilization": 18.0, "resets_at": "2026-11-26T15:00:00.5+00:00"},
            "seven_day": {"utilization": 22, "resets_at": null},
            "seven_day_opus": {"utilization": 5.0},
            "extra_usage": {"is_enabled": false}
        }));
        assert_eq!(w.len(), 2);
        f.store.update_cfg_in_memory("show_model_limits", json!(true));
        let w2 = f.parse(&json!({"seven_day_opus": {"utilization": 5.0}}));
        assert_eq!(w2["seven_day_opus"].title, "Opus");
        assert_eq!(w2["seven_day_opus"].short, "Op");
    }
}
