//! `claudial --diagnose`: checks sign-in and connectivity in a terminal without opening UI.
//! Mirrors macos/Sources/ClaudeUsageWidget/Platform/Diagnostics.swift.
//! Never prints a token. Sends at most one request to the usage endpoint.

use crate::config::{VERSION, claude_dir, creds_path, data_dir, load_json};
use crate::data::fetch::{FetchError, NO_CURL, http_json, http_status, login_ended, parse_usage, read_credentials, usage_url};
use crate::data::{now, ts};
use crate::model::{fmt_day_time, fmt_dur};
use crate::platform::autostart;

pub fn run() -> i32 {
    println!("Claudial {VERSION} diagnostics");
    println!("Data folder: {}", data_dir().display());
    println!("Claude Code folder: {}", claude_dir().display());
    println!(
        "Start at login: {}",
        if autostart::is_enabled() { "on" } else { "off" }
    );
    println!();
    println!("1. Sign-in");
    let cp = creds_path();
    println!("   Reading {}", cp.display());
    let Some(c) = read_credentials() else {
        if load_json(&cp).is_some_and(|v| login_ended(&v)) {
            println!("   Sign-in ended. Claude Code signed you out (its sign-ins end after a while).");
        } else {
            println!("   Not found. No usable access token in {}.", cp.display());
        }
        println!("   Fix: run `claude` in a terminal and sign in with /login, then try again.");
        return 2;
    };
    println!("   Found in: credentials file");
    println!("   Plan: {}", c.plan.as_deref().unwrap_or("unknown"));
    println!(
        "   Refresh token present: {} (Claudial on Linux is read-only and never uses it)",
        if c.has_refresh_token { "yes" } else { "no" }
    );
    let n = now();
    if let Some(e) = c.expires_at_ms {
        let left = e / 1000.0 - n;
        if left > 0.0 {
            println!("   Access token valid for another {}", fmt_dur(left, false));
        } else {
            println!(
                "   Access token EXPIRED {} ago. Run `claude` once to renew it.",
                fmt_dur(-left, false)
            );
            return 3;
        }
    } else {
        println!("   Access token has no expiry time");
    }
    println!();
    let url = usage_url();
    println!("2. Usage endpoint ({url}, one request)");
    let headers = [
        ("Authorization", format!("Bearer {}", c.access_token)),
        ("anthropic-beta", "oauth-2025-04-20".to_string()),
    ];
    match http_json(&url, &headers) {
        Ok(json) => {
            let windows = parse_usage(&json, true);
            if windows.is_empty() {
                let keys = match &json {
                    serde_json::Value::Object(m) => {
                        let mut k: Vec<&str> = m.keys().map(String::as_str).collect();
                        k.sort_unstable();
                        k.join(", ")
                    }
                    _ => "not an object".into(),
                };
                println!("   Answered, but with no known usage windows. Keys: {keys}");
                return 4;
            }
            for w in windows.values() {
                let reset = match &w.resets {
                    Some(r) => format!(
                        "resets {} (in {})",
                        fmt_day_time(r),
                        fmt_dur(ts(r) - n, false)
                    ),
                    None => "no reset time".into(),
                };
                println!("   {:<8} {:5.1}%  {reset}", w.title, w.pct);
            }
            println!();
            println!("OK: Claudial can read your usage.");
            0
        }
        Err(FetchError::Http(status)) => {
            println!("   HTTP {status}: {}", http_status(status).1);
            5
        }
        Err(FetchError::Connection(e)) => {
            println!("   Connection failed: {e}");
            6
        }
        Err(FetchError::NoCurl) => {
            println!("   {NO_CURL}. Claudial needs it to fetch your limits. On Ubuntu or Debian: sudo apt install curl");
            6
        }
        Err(FetchError::Unexpected(e)) => {
            println!("   Unexpected response: {e}");
            7
        }
    }
}
