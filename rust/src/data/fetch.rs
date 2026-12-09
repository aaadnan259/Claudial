//! Plan limits from Anthropic's (undocumented) usage endpoint, via Windows' curl.exe.
//! Secrets travel on stdin or in a short-lived temp file, never on the command line or in
//! the log.

use super::history::History;
use super::{Window, from_ts, limit_meta, now, parse_iso};
use crate::config::{Store, claude_dir, creds_path, load_json, save_json};
use crate::logf;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::io::Write;
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

pub const USAGE_URL: &str = "https://api.anthropic.com/api/oauth/usage";
pub const TOKEN_URLS: [&str; 2] =
    ["https://console.anthropic.com/v1/oauth/token", "https://platform.claude.com/v1/oauth/token"];
/// Least time between two polls when something asks for an early refresh (menu, wake,
/// a reset passing): repeated "Refresh now" clicks can't turn into a burst of requests.
const MIN_GAP: f64 = 20.0;
/// How often to look for a sign-in while there's none (a local file read, no request).
const SIGNIN_RECHECK: f64 = 10.0;
/// How long a rejected sign-in is held (not sent again) before one retry.
const HOLD_SECS: f64 = 1800.0;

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

/// The credentials file's modified time, to notice Claude Code renewing or replacing it.
fn creds_mtime() -> Option<std::time::SystemTime> {
    std::fs::metadata(creds_path()).and_then(|m| m.modified()).ok()
}

/// True for an http(s) URL whose host is this computer (127.0.0.1, localhost or [::1]),
/// with no user info. The only kind of URL the test overrides may point at.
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

/// CUW_USAGE_URL / CUW_TOKEN_URL (testing only) point the widget at a local mock server.
/// The sign-in token is sent to these URLs, so anything but a loopback address is ignored:
/// a stray or planted variable can't send it elsewhere. The value itself isn't logged.
fn test_override(var: &str) -> Option<String> {
    let v = std::env::var(var).ok()?;
    if is_loopback_url(&v) {
        Some(v.trim().to_string()) // the URL that was checked, as on the Mac
    } else {
        logf!("WARNING {var} ignored: test overrides must point at 127.0.0.1, localhost or [::1]");
        None
    }
}
fn usage_url() -> String {
    test_override("CUW_USAGE_URL").unwrap_or_else(|| USAGE_URL.to_string())
}
fn token_urls() -> Vec<String> {
    match test_override("CUW_TOKEN_URL") {
        Some(u) => vec![u],
        None => TOKEN_URLS.iter().map(|s| s.to_string()).collect(),
    }
}

/// Wait after a failed connection (offline, Wi-Fi not back after wake): retry quickly
/// rather than leaving the widget grey for a whole refresh interval.
pub fn offline_retry(fails: u32) -> f64 {
    match fails {
        0 => 0.0,
        1 => 10.0,
        2 => 20.0,
        3 => 40.0,
        _ => 80.0,
    }
}
pub const CLIENT_ID: &str = "9d1c250a-e61b-44d9-88ed-5944d1962f5e"; // Claude Code's public OAuth client id
pub const USER_AGENT: &str = "claude-usage-widget/3.0";
/// The `error` shown with status "signin" when Claude Code ended its own sign-in (it blanks
/// the tokens and writes `loginEnded`, e.g. after the sign-in's time limit): the fix is
/// `/login`, not waiting for a renewal.
pub const SIGNIN_ENDED: &str = "Sign-in ended";

/// A non-empty string value: Claude Code blanks the tokens (rather than removing them)
/// when its sign-in ends, and an empty token must not count as a sign-in.
fn non_empty<'a>(o: &'a serde_json::Map<String, Value>, k: &str) -> Option<&'a str> {
    o.get(k).and_then(Value::as_str).filter(|s| !s.is_empty())
}

/// True if Claude Code marked its sign-in as ended (`loginEnded`, e.g. "time_limit").
pub fn login_ended(o: &serde_json::Map<String, Value>) -> bool {
    match o.get("loginEnded") {
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Bool(b)) => *b,
        Some(Value::Null) | None => false,
        Some(_) => true,
    }
}
const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug)]
pub enum FetchError {
    Http(u16),
    Connection(String),
    Unexpected(String),
}

/// The curl.exe processes of requests in flight, as process handles of our own (duplicated,
/// so they stay valid however std manages the child). `end_in_flight` ends them when the
/// widget quits; otherwise a request in flight outlives the widget by up to 20 s.
static IN_FLIGHT: std::sync::Mutex<Vec<isize>> = std::sync::Mutex::new(Vec::new());

/// Registers a child in IN_FLIGHT until dropped.
struct InFlight(Option<isize>);

impl InFlight {
    fn new(child: &std::process::Child) -> InFlight {
        use std::os::windows::io::AsRawHandle;
        use windows::Win32::Foundation::{DUPLICATE_SAME_ACCESS, DuplicateHandle, HANDLE};
        use windows::Win32::System::Threading::GetCurrentProcess;
        let mut h = HANDLE::default();
        let ok = unsafe {
            DuplicateHandle(GetCurrentProcess(), HANDLE(child.as_raw_handle()), GetCurrentProcess(), &mut h, 0, false, DUPLICATE_SAME_ACCESS)
        }
        .is_ok();
        let h = ok.then_some(h.0 as isize);
        if let Some(h) = h {
            IN_FLIGHT.lock().unwrap().push(h);
        }
        InFlight(h)
    }
}

impl Drop for InFlight {
    fn drop(&mut self) {
        if let Some(h) = self.0 {
            IN_FLIGHT.lock().unwrap().retain(|x| *x != h);
            let _ = unsafe { windows::Win32::Foundation::CloseHandle(windows::Win32::Foundation::HANDLE(h as *mut _)) };
        }
    }
}

/// Ends any curl.exe still running for a request (the widget is quitting).
pub fn end_in_flight() {
    // try_lock: never wait on a fetch thread while quitting
    if let Ok(v) = IN_FLIGHT.try_lock() {
        for h in v.iter() {
            let _ = unsafe { windows::Win32::System::Threading::TerminateProcess(windows::Win32::Foundation::HANDLE(*h as *mut _), 1) };
        }
    }
}

fn curl_path() -> std::path::PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into());
    std::path::PathBuf::from(root).join("System32").join("curl.exe")
}

pub fn http_json(url: &str, headers: &[(&str, String)], body: Option<&str>) -> Result<Value, FetchError> {
    let mut hdr: Vec<(String, String)> = headers.iter().map(|(k, v)| (k.to_string(), v.clone())).collect();
    hdr.push(("User-Agent".into(), USER_AGENT.into()));
    hdr.push(("Accept".into(), "application/json".into()));
    // Secrets never go on the command line or to disk. A GET's headers (with the access
    // token) go through stdin. A POST's body (the token refresh, carrying the refresh
    // token) goes through stdin instead, and its headers are non-secret.
    let mut cmd = Command::new(curl_path());
    // -q (must come first): ignore any .curlrc, which could add redirects or a proxy.
    // No -L: a redirect is never followed, so the token can't be forwarded.
    cmd.args(["-q", "-sS", "--proto", "=https,http", "--max-time", "20", "-w", "\n%{http_code}"]);
    let stdin_text = match body {
        Some(b) => {
            debug_assert!(!hdr.iter().any(|(k, _)| k.eq_ignore_ascii_case("authorization")));
            hdr.push(("Content-Type".into(), "application/json".into()));
            for (k, v) in &hdr {
                cmd.arg("-H").arg(format!("{k}: {v}"));
            }
            cmd.args(["-X", "POST", "--data-binary", "@-"]);
            b.to_string()
        }
        None => {
            cmd.args(["-H", "@-"]);
            hdr.iter().map(|(k, v)| format!("{k}: {v}")).collect::<Vec<_>>().join("\n")
        }
    };
    cmd.arg(url).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.creation_flags(CREATE_NO_WINDOW);
    let out = (|| {
        let mut child = cmd.spawn().map_err(|e| FetchError::Connection(e.to_string()))?;
        let _in_flight = InFlight::new(&child);
        if let Some(mut stdin) = child.stdin.take() {
            let _ = stdin.write_all(stdin_text.as_bytes());
        }
        child.wait_with_output().map_err(|e| FetchError::Connection(e.to_string()))
    })()?;
    if !out.status.success() {
        let err = String::from_utf8_lossy(&out.stderr).trim().chars().take(200).collect::<String>();
        return Err(FetchError::Connection(if err.is_empty() { format!("curl exit {:?}", out.status.code()) } else { err }));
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
    pub status: String, // loading | ok | error | signin | expired
    pub error: String,
    pub updated: Option<f64>,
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
    /// Consecutive connection failures (for the quick offline retry).
    fails: AtomicU32,
    last_poll: AtomicU64,
    /// A sign-in Anthropic rejected (usage 401 and renewal refused): a hash of its tokens
    /// (memory only) and until when not to send it again. Cleared when Claude Code
    /// replaces it, on Check again / Refresh now, or after HOLD_SECS (then retried once).
    held: Mutex<Option<(u64, f64)>>,
    t0: f64,
    /// Called after each poll (posts a message to the UI thread).
    pub on_update: Mutex<Option<Box<dyn Fn() + Send>>>,
}

impl LimitsFetcher {
    pub fn new(store: Arc<Store>, history: Arc<History>, demo: bool) -> LimitsFetcher {
        let mut snap = LimitsSnapshot { windows: BTreeMap::new(), plan: None, status: "loading".into(), error: String::new(), updated: None };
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
            store, history, demo, state: Mutex::new(snap), wake: (Mutex::new(false), Condvar::new()),
            heartbeat: AtomicU64::new(now().to_bits()), stopped: AtomicBool::new(false),
            backoff: AtomicU64::new(0), fails: AtomicU32::new(0), last_poll: AtomicU64::new(0f64.to_bits()),
            held: Mutex::new(None), t0: now(), on_update: Mutex::new(None),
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

    /// Refresh asked for by the user (Check again, Refresh now): unlike a wake or a reset,
    /// it also tries a sign-in that was rejected, in case that was a server hiccup.
    pub fn refresh_by_user(&self) {
        if self.held.lock().unwrap().take().is_some() {
            logf!("trying the rejected sign-in again (asked for)");
        }
        self.refresh_now();
    }

    pub fn set_heartbeat(&self, t: f64) {
        self.heartbeat.store(t.to_bits(), Ordering::Relaxed);
    }

    fn read_oauth() -> Option<serde_json::Map<String, Value>> {
        match load_json(&creds_path())?.get("claudeAiOauth")? {
            Value::Object(m) => Some(m.clone()),
            _ => None,
        }
    }

    /// Renew the access token. Claude Code renews it too, so first re-read the file: if
    /// the CLI already renewed it, use that and don't rotate the refresh token again (a
    /// second rotation could leave a running Claude Code holding a dead refresh token).
    fn refresh_token(&self, oauth: &serde_json::Map<String, Value>) -> Result<serde_json::Map<String, Value>, FetchError> {
        let rt = oauth.get("refreshToken").and_then(Value::as_str).unwrap_or_default().to_string();
        if let Some(cur) = Self::read_oauth() {
            // A different token in the file than the one that just failed or expired means
            // Claude Code renewed it meanwhile: use that instead of rotating again.
            let used = oauth.get("accessToken").and_then(Value::as_str).unwrap_or_default();
            let cur_at = cur.get("accessToken").and_then(Value::as_str).unwrap_or_default();
            let cur_rt = cur.get("refreshToken").and_then(Value::as_str).unwrap_or_default();
            if !cur_at.is_empty() && (cur_at != used || cur_rt != rt) {
                logf!("using the token Claude Code already renewed");
                return Ok(cur);
            }
        }
        let body = json!({"grant_type": "refresh_token", "refresh_token": rt, "client_id": CLIENT_ID}).to_string();
        let mut last = FetchError::Connection("no token endpoint".into());
        let mut tok = None;
        for url in token_urls() {
            match http_json(&url, &[], Some(&body)) {
                Ok(v) => {
                    tok = Some(v);
                    break;
                }
                Err(e) => last = e,
            }
        }
        let tok = tok.ok_or(match last {
            // The token endpoint refused the refresh token (OAuth invalid_grant is a 400):
            // the sign-in can't be renewed here, so it's "expired" (run `claude`), not a
            // network problem.
            FetchError::Http(c) if matches!(c, 400 | 401 | 403) => {
                logf!("WARNING sign-in renewal refused (HTTP {c})");
                FetchError::Http(401)
            }
            e => e,
        })?;
        let mut data = match load_json(&creds_path()) {
            Some(Value::Object(m)) => m,
            _ => serde_json::Map::new(),
        };
        let mut cur = match data.get("claudeAiOauth") {
            Some(Value::Object(m)) => m.clone(),
            _ => serde_json::Map::new(),
        };
        if cur.get("refreshToken").and_then(Value::as_str) != Some(rt.as_str()) {
            return Ok(cur); // the CLI refreshed it meanwhile
        }
        let access = tok.get("access_token").and_then(Value::as_str).ok_or_else(|| FetchError::Unexpected("token response".into()))?;
        cur.insert("accessToken".into(), json!(access));
        if let Some(r) = tok.get("refresh_token").and_then(Value::as_str) {
            cur.insert("refreshToken".into(), json!(r));
        }
        let exp = tok.get("expires_in").and_then(Value::as_i64).unwrap_or(3600);
        cur.insert("expiresAt".into(), json!(((now() + exp as f64) * 1000.0) as i64));
        data.insert("claudeAiOauth".into(), Value::Object(cur.clone()));
        if let Err(e) = save_json(&creds_path(), &Value::Object(data)) {
            // The refresh token was rotated server-side; losing it would sign Claude Code out.
            logf!("ERROR couldn't save the renewed sign-in to the credentials file: {e}");
        } else {
            logf!("refreshed access token");
        }
        Ok(cur)
    }

    pub fn parse(&self, resp: &Value) -> BTreeMap<String, Window> {
        let mut out = BTreeMap::new();
        let Value::Object(m) = resp else { return out };
        let show_models = self.store.cfg_bool("show_model_limits");
        for (key, val) in m {
            let Value::Object(v) = val else { continue };
            let Some(pct) = v.get("utilization").and_then(Value::as_f64) else { continue };
            let (title, sub, short) = if let Some((t, s, sh)) = limit_meta(key) {
                (t.to_string(), s.to_string(), sh.to_string())
            } else if let (Some(rest), true) = (key.strip_prefix("seven_day_"), show_models) {
                let name: String = rest
                    .split('_')
                    .map(|w| {
                        let mut c = w.chars();
                        c.next().map(|f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect::<String>()).unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join(" ");
                let short: String = name.chars().take(2).collect();
                (name, "Dedicated weekly limit".into(), short)
            } else {
                continue;
            };
            let resets = parse_iso(v.get("resets_at").and_then(Value::as_str));
            out.insert(key.clone(), Window { title, sub, short, pct, resets });
        }
        out
    }

    fn demo_windows(&self) -> BTreeMap<String, Window> {
        let base = self.t0;
        // CUW_DEMO_STILL=1 holds the values steady (for measuring idle cost with the card open).
        let el = if std::env::var_os("CUW_DEMO_STILL").is_some() { 0.0 } else { now() - self.t0 };
        // CUW_DEMO_SCENARIO: warn (80%), crit (93%), pending (the session resets 20 s in,
        // after updates stop at 15 s, so the "reset · updating" state shows).
        let scenario = std::env::var("CUW_DEMO_SCENARIO").unwrap_or_default();
        let (pct, reset) = match scenario.as_str() {
            "warn" => (80.0, base + 2.0 * 3600.0 + 50.0 * 60.0),
            "crit" => (93.0, base + 2.0 * 3600.0 + 50.0 * 60.0),
            "pending" => (64.0, base + 20.0),
            _ => ((52.0 + el / 10.0).min(100.0), base + 2.0 * 3600.0 + 50.0 * 60.0),
        };
        BTreeMap::from([
            ("five_hour".to_string(), Window { title: "Session".into(), sub: "5h sliding window".into(), short: "5h".into(),
                pct, resets: Some(from_ts(reset)) }),
            ("seven_day".to_string(), Window { title: "Weekly".into(), sub: "All models".into(), short: "Wk".into(),
                pct: 22.0, resets: Some(from_ts(base + (4.0 * 24.0 + 2.0) * 3600.0)) }),
        ])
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
                self.set_status("error", "Offline"); // demo-only: simulate losing the network
                return;
            }
            let scenario = std::env::var("CUW_DEMO_SCENARIO").unwrap_or_default();
            if scenario == "pending" && now() - self.t0 > 15.0 {
                return; // no new data after the (demo) reset
            }
            // The first-run screens, without touching the real sign-in.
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
        let file = Self::read_oauth();
        let Some(mut oauth) = file.clone().filter(|o| non_empty(o, "accessToken").is_some()) else {
            // No Claude Code folder at all = Claude Code was never set up on this PC, which
            // needs different help from "installed but not signed in".
            let setup = std::env::var_os("CUW_CREDS_PATH").is_none() && !claude_dir().is_dir();
            // A sign-in Claude Code ended itself: say so. Nothing is sent (the tokens are blank).
            let ended = !setup && file.as_ref().is_some_and(login_ended);
            let (st, err) = if setup { ("setup", "") } else if ended { ("signin", SIGNIN_ENDED) } else { ("signin", "") };
            let changed = { let s = self.state.lock().unwrap(); s.status != st || s.error != err };
            if ended && changed {
                logf!("Claude Code's sign-in ended; waiting for /login (nothing is sent until then)");
            }
            self.set_status(st, err);
            return;
        };
        // Don't send a sign-in Anthropic already rejected (nor try renewing it again).
        let key = creds_key(&oauth);
        {
            let mut held = self.held.lock().unwrap();
            match *held {
                Some((k, until)) if k == key && now() < until => return, // still "expired"; nothing sent
                Some((k, _)) => {
                    *held = None;
                    logf!("{}", if k == key { "trying the rejected sign-in again (30 min passed)" } else { "the sign-in changed; trying it" });
                }
                None => {}
            }
        }
        // A request goes out now: early refreshes keep MIN_GAP from this one. (Checks that
        // only read the local file don't count, so a new sign-in isn't kept waiting.)
        self.last_poll.store(now().to_bits(), Ordering::Relaxed);
        let plan = oauth.get("subscriptionType").and_then(Value::as_str).filter(|s| !s.is_empty()).map(|s| {
            let mut c = s.chars();
            c.next().map(|f| f.to_uppercase().chain(c.flat_map(char::to_lowercase)).collect::<String>()).unwrap_or_default()
        });
        let result: Result<BTreeMap<String, Window>, FetchError> = (|| {
            let has_refresh = non_empty(&oauth, "refreshToken").is_some();
            if let Some(exp) = oauth.get("expiresAt").and_then(Value::as_f64)
                && exp / 1000.0 < now() && has_refresh {
                    oauth = self.refresh_token(&oauth)?;
                }
            let hdr = |o: &serde_json::Map<String, Value>| {
                vec![("Authorization", format!("Bearer {}", o.get("accessToken").and_then(Value::as_str).unwrap_or_default())),
                     ("anthropic-beta", "oauth-2025-04-20".to_string())]
            };
            let url = usage_url();
            let resp = match http_json(&url, &hdr(&oauth), None) {
                Err(FetchError::Http(401)) if has_refresh => {
                    oauth = self.refresh_token(&oauth)?;
                    http_json(&url, &hdr(&oauth), None)?
                }
                r => r?,
            };
            let windows = self.parse(&resp);
            if windows.is_empty() {
                // Never show an unrecognised response as 0%: keep the last values, flag stale.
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
                    s.plan = plan;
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
                    // `oauth` is the sign-in last sent (or whose renewal was refused).
                    *self.held.lock().unwrap() = Some((creds_key(&oauth), now() + HOLD_SECS));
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
        }
    }

    pub fn next_wait(&self) -> f64 {
        if self.demo {
            return 3.0;
        }
        let interval = self.store.cfg_u64("limits_refresh_seconds").max(30) as f64;
        // Not set up / not signed in: the poll only reads a local file (no request), so
        // look again soon, and a fresh /login shows up within seconds.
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
            // Wait in short steps against the wall clock: Windows timed waits don't
            // advance while the PC sleeps, so one long wait can overrun by hours.
            let mut deadline = now() + self.next_wait();
            // Sign-in expired: Claude Code renews it when the user runs `claude`. Watch the
            // file (a local stat, no request) and try again as soon as it changes.
            let expired = !self.demo && self.state.lock().unwrap().status == "expired";
            let mut mtime = if expired { creds_mtime() } else { None };
            let (m, c) = &self.wake;
            let mut woke = m.lock().unwrap();
            while now() < deadline && !self.stopped.load(Ordering::Relaxed) {
                if expired {
                    let cur = creds_mtime();
                    if cur != mtime {
                        mtime = cur;
                        logf!("credentials file changed; checking the sign-in again");
                        let earliest = f64::from_bits(self.last_poll.load(Ordering::Relaxed)) + MIN_GAP;
                        deadline = deadline.min(earliest.max(now()));
                    }
                }
                if *woke {
                    *woke = false;
                    // An early refresh was asked for. Not while rate-limited (that's what
                    // got us blocked), and never sooner than MIN_GAP after the last poll.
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

    #[test]
    fn quitting_ends_a_request_in_flight() {
        // a server that accepts the connection and never answers: curl waits (up to 20 s)
        let srv = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/usage", srv.local_addr().unwrap());
        let hold = std::thread::spawn(move || {
            let c = srv.accept();
            std::thread::sleep(std::time::Duration::from_secs(25));
            drop(c);
        });
        let t0 = std::time::Instant::now();
        let req = std::thread::spawn(move || http_json(&url, &[], None));
        while IN_FLIGHT.lock().unwrap().is_empty() && t0.elapsed().as_secs() < 10 {
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        assert!(!IN_FLIGHT.lock().unwrap().is_empty(), "curl never started");
        std::thread::sleep(std::time::Duration::from_millis(300));
        end_in_flight();
        let r = req.join().unwrap();
        assert!(matches!(r, Err(FetchError::Connection(_))), "the request should fail once curl is ended");
        assert!(t0.elapsed().as_secs() < 8, "ended at once, not after curl's 20 s limit: {:?}", t0.elapsed());
        assert!(IN_FLIGHT.lock().unwrap().is_empty(), "its handle is released");
        drop(hold);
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
        assert_ne!(creds_key(&o("a", "r")), creds_key(&o("b", "r"))); // Claude Code renewed the access token
        assert_ne!(creds_key(&o("a", "r")), creds_key(&o("a", "s"))); // ...or the refresh token
        // Check again clears a hold
        let f = fetcher();
        *f.held.lock().unwrap() = Some((1, now() + HOLD_SECS));
        f.refresh_by_user();
        assert!(f.held.lock().unwrap().is_none());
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
        f.set_status("expired", "Sign-in expired"); // a request each time: normal interval
        assert_eq!(f.next_wait(), normal);
    }

    #[test]
    fn parse_known_windows_and_skips_others() {
        let f = fetcher();
        let w = f.parse(&json!({
            "five_hour": {"utilization": 18.0, "resets_at": "2026-11-26T15:00:00.5+00:00"},
            "seven_day": {"utilization": 22, "resets_at": null},
            "seven_day_opus": {"utilization": 5.0},
            "extra_usage": {"is_enabled": false},
            "something_new": 3
        }));
        assert_eq!(w.len(), 2);
        assert_eq!(w["five_hour"].pct, 18.0);
        assert_eq!(w["five_hour"].title, "Session");
        assert!(w["five_hour"].resets.is_some());
        assert_eq!(w["seven_day"].resets, None);
    }

    #[test]
    fn model_limits_only_when_enabled() {
        let f = fetcher();
        f.store.update_cfg_in_memory("show_model_limits", json!(true));
        let w = f.parse(&json!({"seven_day_opus": {"utilization": 5.0}}));
        assert_eq!(w["seven_day_opus"].title, "Opus");
        assert_eq!(w["seven_day_opus"].short, "Op");
    }

    #[test]
    fn rate_limit_backoff_grows_and_caps() {
        let mut b = 0;
        let mut seen = vec![];
        for _ in 0..5 {
            b = next_backoff(b);
            seen.push(b);
        }
        assert_eq!(seen, vec![120, 240, 480, 900, 900]);
        // a real (non-demo) fetcher: demo mode always waits 3 s
        let f = LimitsFetcher::new(Arc::new(Store::for_tests()), Arc::new(History::new(vec![], false)), false);
        let base = f.next_wait();
        assert_eq!(base, 120.0);
        f.backoff.store(240, Ordering::Relaxed);
        assert_eq!(f.next_wait(), base + 240.0);
    }

    #[test]
    fn offline_retries_quickly_then_backs_off() {
        assert_eq!((1..=6).map(offline_retry).collect::<Vec<_>>(), vec![10.0, 20.0, 40.0, 80.0, 80.0, 80.0]);
        let f = LimitsFetcher::new(Arc::new(Store::for_tests()), Arc::new(History::new(vec![], false)), false);
        f.fails.store(1, Ordering::Relaxed);
        assert_eq!(f.next_wait(), 10.0);
        f.fails.store(0, Ordering::Relaxed);
        assert_eq!(f.next_wait(), 120.0);
    }

    #[test]
    fn uses_the_token_claude_code_already_renewed() {
        // The credentials file already holds a newer token than the one that failed:
        // renewing again would rotate the refresh token under Claude Code, so don't.
        let p = std::env::temp_dir().join(format!("cuw-creds-{}.json", std::process::id()));
        std::fs::write(&p, r#"{"claudeAiOauth":{"accessToken":"at-cli","refreshToken":"rt-cli","expiresAt":9999999999999}}"#).unwrap();
        // SAFETY: tests touching CUW_CREDS_PATH run only here.
        unsafe { std::env::set_var("CUW_CREDS_PATH", &p) };
        let f = fetcher();
        let mut old = serde_json::Map::new();
        old.insert("accessToken".into(), json!("at-old"));
        old.insert("refreshToken".into(), json!("rt-old"));
        let got = f.refresh_token(&old).ok().unwrap(); // no network: returns the file's token
        assert_eq!(got.get("accessToken").and_then(Value::as_str), Some("at-cli"));

        // (Same test: CUW_CREDS_PATH is process-wide.) Claude Code ended its sign-in: blank
        // tokens + loginEnded. That's "sign-in ended", and nothing is sent (no network here).
        let live = LimitsFetcher::new(Arc::new(Store::for_tests()), Arc::new(History::new(vec![], false)), false);
        std::fs::write(&p, r#"{"claudeAiOauth":{"accessToken":"","refreshToken":"","expiresAt":0,"loginEnded":"time_limit"}}"#).unwrap();
        live.poll_once();
        let s = live.state.lock().unwrap().clone();
        assert_eq!((s.status.as_str(), s.error.as_str()), ("signin", SIGNIN_ENDED));
        assert_eq!(live.next_wait(), SIGNIN_RECHECK, "a fresh /login shows up within seconds");
        // Blank tokens without the marker: plain "not signed in", still nothing sent.
        std::fs::write(&p, r#"{"claudeAiOauth":{"accessToken":"","refreshToken":""}}"#).unwrap();
        live.poll_once();
        let s = live.state.lock().unwrap().clone();
        assert_eq!((s.status.as_str(), s.error.as_str()), ("signin", ""));
        unsafe { std::env::remove_var("CUW_CREDS_PATH") };
        let _ = std::fs::remove_file(&p);
    }

    #[test]
    fn login_ended_marker() {
        let o = |v: Value| match json!({"accessToken": "", "loginEnded": v}) { Value::Object(m) => m, _ => unreachable!() };
        assert!(login_ended(&o(json!("time_limit"))));
        assert!(login_ended(&o(json!(true))));
        assert!(!login_ended(&o(json!(""))));
        assert!(!login_ended(&o(json!(false))));
        assert!(!login_ended(&o(Value::Null)));
        assert!(!login_ended(&serde_json::Map::new()));
    }

    #[test]
    fn http_errors_map_to_honest_statuses() {
        assert_eq!(http_status(401), ("expired", "Sign-in expired".to_string()));
        assert_eq!(http_status(403), ("error", "Access denied (HTTP 403)".to_string()));
        assert_eq!(http_status(429), ("error", "Rate-limited, retrying".to_string()));
        assert_eq!(http_status(503), ("error", "HTTP 503".to_string()));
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
            "file:///C:/x",
            "127.0.0.1:8765",
            "",
            // also in the Mac test: backslash, an unclosed bracket, an @ with a combining mark
            "http://localhost\\@evil.com/",
            "http://[::1/",
            "http://localhost:1@\u{301}evil.com/",
        ] {
            assert!(!is_loopback_url(bad), "{bad}");
        }
    }

    #[test]
    fn unparseable_response_is_empty() {
        assert!(fetcher().parse(&json!([1, 2])).is_empty());
    }
}
