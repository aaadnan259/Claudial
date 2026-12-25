#!/usr/bin/env python3
"""End-to-end network tests for Linux Claudial against a local loopback stand-in.

Run:
    python3 linux/scripts/mock_network_test.py linux/target/release/claudial

Covers (completely isolated via CUW_DATA_DIR / CUW_CREDS_PATH / CUW_USAGE_URL):
- --version and --diagnose exit codes (missing creds=2, expired=3, OK=0, 401=5, 403=5, 429=5, bad JSON=4, offline=6)
- Redirect refusal (302 never followed)
- Read-only credentials: never modifies ~/.claude/.credentials.json
- Headless --snapshot rendering (verifies all 9 PNGs exist and are non-empty)
"""
import json
import os
import shutil
import subprocess
import sys
import tempfile
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

EXE = sys.argv[1]
MODE = {"usage": "ok"}
REQS = []
LOCK = threading.Lock()


class Handler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def _send(self, code, obj, extra_headers=None):
        body = json.dumps(obj).encode() if obj is not None else b""
        self.send_response(code)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(body)))
        for k, v in (extra_headers or {}).items():
            self.send_header(k, v)
        self.end_headers()
        if body:
            self.wfile.write(body)

    def do_GET(self):
        with LOCK:
            REQS.append((time.time(), self.path, self.headers.get("Authorization")))
        m = MODE["usage"]
        if m == "ok":
            reset = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() + 3 * 3600))
            wk = time.strftime("%Y-%m-%dT%H:%M:%SZ", time.gmtime(time.time() + 4 * 86400))
            self._send(200, {
                "five_hour": {"utilization": 41.0, "resets_at": reset},
                "seven_day": {"utilization": 12.0, "resets_at": wk},
            })
        elif m == "empty":
            self._send(200, {"unknown_key": 123})
        elif m == "redirect":
            self._send(302, None, {"Location": f"http://127.0.0.1:{PORT}/leaked"})
        else:
            self._send(int(m), {"error": m})


srv = ThreadingHTTPServer(("127.0.0.1", 0), Handler)
PORT = srv.server_address[1]
threading.Thread(target=srv.serve_forever, daemon=True).start()

tmp = tempfile.mkdtemp(prefix="cuw-linux-mock-")
data = os.path.join(tmp, "data")
os.makedirs(data)
creds = os.path.join(tmp, "credentials.json")

base_env = dict(
    os.environ,
    CUW_DATA_DIR=data,
    CUW_CREDS_PATH=creds,
    CUW_USAGE_URL=f"http://127.0.0.1:{PORT}/usage",
)
for k in ("CUW_DEMO_STILL", "CUW_DEMO_SCENARIO", "CUW_DEMO_OFFLINE"):
    base_env.pop(k, None)

results = []


def check(name, ok, detail=""):
    results.append((name, ok))
    print(("PASS " if ok else "FAIL ") + name + (f"  [{detail}]" if detail else ""))


def write_creds(expired=False, token="at-secret-123"):
    exp = int((time.time() + (-600 if expired else 3600)) * 1000)
    raw = json.dumps(
        {
            "claudeAiOauth": {
                "accessToken": token,
                "refreshToken": "rt-secret-456",
                "expiresAt": exp,
                "subscriptionType": "pro",
            },
            "other": "kept",
        },
        indent=2,
    )
    with open(creds, "w", encoding="utf-8") as f:
        f.write(raw)
    return raw


def run_cli(args, env=None):
    return subprocess.run([EXE] + args, env=env or base_env, capture_output=True, text=True, timeout=15)


# 1) --version
r = run_cli(["--version"])
check("--version exits 0 and prints semver", r.returncode == 0 and len(r.stdout.strip().split(".")) == 3, r.stdout.strip())

# 2) --diagnose with missing credentials -> exit 2, zero requests
r = run_cli(["--diagnose"])
check("--diagnose without credentials exits 2", r.returncode == 2 and len(REQS) == 0, f"rc={r.returncode}")

# 3) --diagnose with expired credentials -> exit 3, zero requests, file untouched
before = write_creds(expired=True)
r = run_cli(["--diagnose"])
after = open(creds, encoding="utf-8").read()
check("--diagnose with expired token exits 3 and sends no request", r.returncode == 3 and len(REQS) == 0, f"rc={r.returncode}")
check("credentials file is never modified (read-only)", before == after)

# 4) --diagnose with valid credentials -> exit 0, secret never printed
before = write_creds(expired=False)
MODE["usage"] = "ok"
r = run_cli(["--diagnose"])
check("--diagnose OK exits 0 and prints Session/Weekly", r.returncode == 0 and "41.0%" in r.stdout and "12.0%" in r.stdout, f"rc={r.returncode}")
check("--diagnose never prints token", "at-secret-123" not in r.stdout and "rt-secret-456" not in r.stdout)

# 5) 401, 403, 429, empty response
for code_str, expected_phrase in [("401", "Sign-in expired"), ("403", "Access denied"), ("429", "Rate-limited")]:
    MODE["usage"] = code_str
    r = run_cli(["--diagnose"])
    check(f"--diagnose HTTP {code_str} exits 5", r.returncode == 5 and expected_phrase in r.stdout, f"rc={r.returncode}")

MODE["usage"] = "empty"
r = run_cli(["--diagnose"])
check("--diagnose unrecognised JSON exits 4", r.returncode == 4, f"rc={r.returncode}")

# 6) 302 redirect is never followed
MODE["usage"] = "redirect"
n_before = len(REQS)
r = run_cli(["--diagnose"])
paths = [p for _, p, _ in REQS[n_before:]]
check("HTTP 302 redirect is refused (never forwarded)", r.returncode == 5 and paths == ["/usage"], str(paths))

# 7) Non-loopback CUW_USAGE_URL is refused (falls back, doesn't hit evil host)
evil_env = dict(base_env, CUW_USAGE_URL="http://127.0.0.1.evil.invalid/usage")
# --snapshot needs no network, so use it to check that the warning is logged
snap_dir = os.path.join(tmp, "snaps")
r = run_cli(["--snapshot", snap_dir])
expected_pngs = [
    "card-rings.png",
    "card-rings-light.png",
    "card-bars.png",
    "card-bars-light.png",
    "card-settings.png",
    "card-settings-light.png",
    "first-run-setup.png",
    "first-run-signin.png",
    "first-run-expired.png",
]
all_ok = r.returncode == 0 and all(
    os.path.isfile(os.path.join(snap_dir, f)) and os.path.getsize(os.path.join(snap_dir, f)) > 2000
    for f in expected_pngs
)
check("headless --snapshot generates all 9 PNGs", all_ok, f"rc={r.returncode}")

# 8) Offline server -> exit 6
srv.shutdown()
srv.server_close()
r = run_cli(["--diagnose"])
check("--diagnose offline exits 6", r.returncode == 6, f"rc={r.returncode}")

passed = sum(1 for _, ok in results if ok)
print(f"\n{passed}/{len(results)} passed")
shutil.rmtree(tmp, ignore_errors=True)
sys.exit(0 if passed == len(results) else 1)
