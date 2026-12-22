//! Checks the shared test table in shared/fixtures/parity_cases.json.
//! Windows (rust/), macOS (macos/), and Linux (linux/) all check every case here
//! so formatting and honesty rules can never drift apart.

use crate::config::Store;
use crate::data::fetch::{LimitsFetcher, LimitsSnapshot, http_status, next_backoff, offline_retry};
use crate::data::history::{History, Sample};
use crate::data::{Window, from_ts, iso, parse_iso, reset_key, ts};
use crate::model::{
    FreshState, Verdict, build_model, display_pct, fmt_age, fmt_dur, fmt_eta, fmt_tokens, forecast_verdict, freshness,
};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::sync::Arc;

fn cases() -> Value {
    serde_json::from_str(include_str!("../../shared/fixtures/parity_cases.json")).unwrap()
}

fn num(v: &Value) -> Option<f64> {
    match v {
        Value::String(s) if s == "inf" => Some(f64::INFINITY),
        _ => v.as_f64(),
    }
}

fn verdict_name(v: Verdict) -> &'static str {
    match v {
        Verdict::Reached => "reached",
        Verdict::Unknown => "unknown",
        Verdict::Steady => "steady",
        Verdict::Hit => "hit",
        Verdict::AroundReset => "around_reset",
        Verdict::Under => "under",
        Verdict::Stale => "stale",
    }
}

#[test]
fn formatting() {
    let c = cases();
    for r in c["display_pct"].as_array().unwrap() {
        assert_eq!(display_pct(r[0].as_f64().unwrap()), r[1].as_i64().unwrap(), "display_pct {r}");
    }
    for r in c["fmt_eta"].as_array().unwrap() {
        assert_eq!(fmt_eta(r[0].as_f64().unwrap()), r[1].as_str().unwrap(), "fmt_eta {r}");
    }
    for r in c["fmt_dur"].as_array().unwrap() {
        assert_eq!(
            fmt_dur(r[0].as_f64().unwrap(), r[1].as_bool().unwrap()),
            r[2].as_str().unwrap(),
            "fmt_dur {r}"
        );
    }
    for r in c["fmt_tokens"].as_array().unwrap() {
        assert_eq!(fmt_tokens(r[0].as_f64().unwrap()), r[1].as_str().unwrap(), "fmt_tokens {r}");
    }
    for r in c["fmt_age"].as_array().unwrap() {
        assert_eq!(fmt_age(r[0].as_f64().unwrap()), r[1].as_str().unwrap(), "fmt_age {r}");
    }
}

#[test]
fn times_and_keys() {
    let c = cases();
    for r in c["parse_iso"].as_array().unwrap() {
        let got = parse_iso(r[0].as_str()).map(|d| ts(&d));
        match r[1].as_f64() {
            Some(want) => assert!((got.unwrap() - want).abs() < 1e-5, "parse_iso {r}: {got:?}"),
            None => assert!(got.is_none(), "parse_iso {r}: {got:?}"),
        }
    }
    for r in c["reset_key"].as_array().unwrap() {
        let d = parse_iso(r[0].as_str());
        assert_eq!(reset_key(d.as_ref()), r[1].as_str().unwrap(), "reset_key {r}");
    }
}

#[test]
fn verdicts_and_freshness() {
    let c = cases();
    for r in c["forecast_verdict"].as_array().unwrap() {
        let v = forecast_verdict(r[0].as_f64().unwrap(), num(&r[1]), num(&r[2]));
        assert_eq!(verdict_name(v), r[3].as_str().unwrap(), "forecast_verdict {r}");
    }
    let f = &c["freshness"];
    let (now, interval) = (f["now"].as_f64().unwrap(), f["interval"].as_f64().unwrap());
    for r in f["cases"].as_array().unwrap() {
        let updated = r[2].as_f64().map(|age| now - age);
        let got = freshness(
            r[0].as_str().unwrap(),
            r[1].as_str().unwrap(),
            updated,
            r[3].as_bool().unwrap(),
            interval,
            now,
        );
        let state = match got.state {
            FreshState::Fresh => "fresh",
            FreshState::Stale => "stale",
            FreshState::None => "none",
        };
        assert_eq!(
            (state, got.label.as_str(), got.reason.as_str()),
            (r[4].as_str().unwrap(), r[5].as_str().unwrap(), r[6].as_str().unwrap()),
            "freshness {r}"
        );
    }
}

#[test]
fn fetch_policy() {
    let c = cases();
    for r in c["http_status"].as_array().unwrap() {
        let (s, e) = http_status(r[0].as_u64().unwrap() as u16);
        assert_eq!((s, e.as_str()), (r[1].as_str().unwrap(), r[2].as_str().unwrap()), "http_status {r}");
    }
    let mut b = 0;
    for want in c["backoff_sequence"].as_array().unwrap() {
        b = next_backoff(b);
        assert_eq!(b, want.as_u64().unwrap());
    }
    for r in c["offline_retry"].as_array().unwrap() {
        assert_eq!(offline_retry(r[0].as_u64().unwrap() as u32), r[1].as_f64().unwrap(), "offline_retry {r}");
    }
}

fn check_windows(got: &BTreeMap<String, Window>, want: &Value) {
    for (k, w) in want.as_object().unwrap() {
        let g = got.get(k).unwrap_or_else(|| panic!("missing {k}"));
        assert_eq!(g.title, w["title"].as_str().unwrap());
        assert_eq!(g.short, w["short"].as_str().unwrap());
        assert_eq!(g.pct, w["pct"].as_f64().unwrap());
        match w["resets"].as_f64() {
            Some(t) => assert!((ts(g.resets.as_ref().unwrap()) - t).abs() < 1e-5),
            None => assert!(g.resets.is_none()),
        }
    }
}

#[test]
fn usage_response() {
    let c = cases();
    let u = &c["usage_response"];
    let f = LimitsFetcher::new(Arc::new(Store::for_tests()), Arc::new(History::new(vec![], false)), true);
    let got = f.parse(&u["input"]);
    assert_eq!(got.len(), u["expected"].as_object().unwrap().len());
    check_windows(&got, &u["expected"]);
    f.store.update_cfg_in_memory("show_model_limits", json!(true));
    let got = f.parse(&u["input"]);
    check_windows(&got, &u["expected"]);
    check_windows(&got, &u["expected_with_models"]);
}

#[test]
fn alerts() {
    let c = cases();
    let start = c["alerts"]["now"].as_f64().unwrap();
    for case in c["alerts"]["cases"].as_array().unwrap() {
        let store = Store::for_tests();
        for step in case[1].as_array().unwrap() {
            let at = start + step["at"].as_f64().unwrap();
            let w = |v: &Value| Window {
                title: String::new(),
                sub: String::new(),
                short: String::new(),
                pct: v[0].as_f64().unwrap(),
                resets: v[1].as_f64().map(|r| from_ts(start + r)),
            };
            let lim = LimitsSnapshot {
                windows: BTreeMap::from([
                    ("five_hour".into(), w(&step["five"])),
                    ("seven_day".into(), w(&step["week"])),
                ]),
                plan: None,
                status: step["status"].as_str().unwrap_or("ok").into(),
                error: String::new(),
                updated: Some(at - step["age"].as_f64().unwrap_or(0.0)),
            };
            let mut m = build_model(&lim, &History::new(vec![], false), 120.0, at);
            m.verdict = match step["verdict"].as_str() {
                Some("hit") => Some(Verdict::Hit),
                Some("under") => Some(Verdict::Under),
                _ => None,
            };
            m.eta = step["eta"].as_f64();
            let got: Vec<String> =
                crate::alerts::check(&store, &lim, &m, from_ts(at)).into_iter().map(|(title, _)| title).collect();
            let want: Vec<&str> = step["expect"].as_array().unwrap().iter().map(|t| t.as_str().unwrap()).collect();
            assert_eq!(got, want, "alerts {}: {step}", case[0]);
        }
    }
}

#[test]
fn eta_and_history_line() {
    let c = cases();
    let e = &c["eta"];
    let now = e["now"].as_f64().unwrap();
    let resets = now + e["resets_in"].as_f64().unwrap();
    for name in ["rising", "flat"] {
        let k = &e[name];
        let (start, per_min) = (k["start"].as_f64().unwrap(), k["per_min"].as_f64().unwrap());
        let r = iso(&from_ts(resets));
        let h = History::new(
            (0..10)
                .map(|i| Sample {
                    t: now - 540.0 + i as f64 * 60.0,
                    w: BTreeMap::from([("five_hour".to_string(), (start + per_min * i as f64, Some(r.clone())))]),
                })
                .collect(),
            false,
        );
        let w = Window {
            title: "Session".into(),
            sub: String::new(),
            short: "5h".into(),
            pct: k["window_pct"].as_f64().unwrap(),
            resets: Some(from_ts(resets)),
        };
        let got = h.eta_seconds_at("five_hour", &w, now).unwrap();
        let want = num(&k["expected"]).unwrap();
        if want.is_infinite() {
            assert!(got.is_infinite(), "{name}: {got}");
        } else {
            assert!((got - want).abs() < 1.0, "{name}: {got}");
        }
    }
    let s: Sample = serde_json::from_str(c["history_line"].as_str().unwrap()).unwrap();
    assert_eq!(s.w["five_hour"].0, 12.5);
    assert_eq!(s.w["seven_day"], (3.0, None));
}
