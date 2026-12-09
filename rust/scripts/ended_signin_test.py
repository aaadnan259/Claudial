"""Ended sign-in journey with a fake CLAUDE_CONFIG_DIR and a local mock server (no real sign-in):
Claude Code ended its sign-in (blank tokens + "loginEnded") -> "Sign-in ended", and nothing is sent
(no usage request, no renewal with a blank token); then `/login` writes a new sign-in -> noticed
within seconds, without a restart. Optionally saves a screenshot of the card (needs Pillow).

Run (quit the installed widget first): python rust/scripts/ended_signin_test.py <exe> [card.png]
"""
import ctypes, json, os, subprocess, sys, tempfile, threading, time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

exe = sys.argv[1]
shot = sys.argv[2] if len(sys.argv) > 2 else None
u = ctypes.windll.user32
try:
    ctypes.windll.shcore.SetProcessDpiAwareness(2)
except OSError:
    pass
REQS = []


class H(BaseHTTPRequestHandler):
    def do_POST(self):  # a renewal: must never happen with a blank refresh token
        REQS.append((time.time(), "POST", ""))
        self.rfile.read(int(self.headers.get("Content-Length", 0)))
        self.send_response(400); self.end_headers()

    def do_GET(self):
        REQS.append((time.time(), self.path, self.headers.get("Authorization", "")))
        body = json.dumps({"five_hour": {"utilization": 12.0, "resets_at": None},
                           "seven_day": {"utilization": 34.0, "resets_at": None}}).encode()
        self.send_response(200)
        self.send_header("Content-Type", "application/json")
        self.end_headers()
        self.wfile.write(body)

    def log_message(self, *a):
        pass


srv = ThreadingHTTPServer(("127.0.0.1", 0), H)
threading.Thread(target=srv.serve_forever, daemon=True).start()
port = srv.server_address[1]

tmp = tempfile.mkdtemp(prefix="cuw-ended-")
data = os.path.join(tmp, "data"); os.makedirs(data)
cc = os.path.join(tmp, "claude-config"); os.makedirs(cc)
proj = os.path.join(tmp, "projects"); os.makedirs(proj)
json.dump({"autostart_initialized": True}, open(os.path.join(data, "state.json"), "w"))
json.dump({"limits_refresh_seconds": 30}, open(os.path.join(data, "config.json"), "w"))
env = dict(os.environ, CUW_DATA_DIR=data, CLAUDE_CONFIG_DIR=cc, CUW_PROJECTS_DIR=proj,
           CUW_USAGE_URL=f"http://127.0.0.1:{port}/usage", CUW_TOKEN_URL=f"http://127.0.0.1:{port}/token")
for k in ("CUW_CREDS_PATH", "CUW_DEMO_SCENARIO"):
    env.pop(k, None)
creds_file = os.path.join(cc, ".credentials.json")


def log():
    p = os.path.join(data, "widget.log")
    return open(p, encoding="utf-8").read() if os.path.exists(p) else ""


# What Claude Code leaves behind when its sign-in ends.
json.dump({"claudeAiOauth": {"accessToken": "", "refreshToken": "", "expiresAt": 0, "scopes": [],
                             "subscriptionType": "pro", "loginEnded": "time_limit"}}, open(creds_file, "w"))
res = []
p = subprocess.Popen([exe], env=env)
time.sleep(25)  # several 10 s sign-in rechecks
res.append(("ended sign-in: nothing sent", len(REQS) == 0, f"{len(REQS)} req"))
lg = log()
res.append(("log says the sign-in ended", "sign-in ended" in lg, ""))
res.append(("no renewal attempted", "renewal" not in lg, ""))
if shot:
    host = u.FindWindowW("ClaudeUsageWidgetHost", None)
    u.PostMessageW(host, 0x8003, 0, 0)  # open the card
    time.sleep(2.5)
    card = u.FindWindowW(None, "ClaudeUsageCard")
    from ctypes import wintypes
    r = wintypes.RECT(); u.GetWindowRect(card, ctypes.byref(r))
    from PIL import ImageGrab
    ImageGrab.grab(bbox=(r.left, r.top, r.right, r.bottom), all_screens=True).save(shot)
    res.append(("card screenshot saved", os.path.exists(shot), shot))
# `/login`: Claude Code writes a fresh sign-in.
exp = int((time.time() + 3600) * 1000)
json.dump({"claudeAiOauth": {"accessToken": "fresh-at", "refreshToken": "fresh-rt", "expiresAt": exp,
                             "subscriptionType": "pro"}}, open(creds_file, "w"))
t0 = time.time()
while time.time() - t0 < 15 and not any(r[1] == "/usage" for r in REQS):
    time.sleep(0.25)
dt = time.time() - t0
ok = any(r[1] == "/usage" and "fresh-at" in r[2] for r in REQS)
res.append(("new sign-in noticed without restart", ok, f"{dt:.1f} s"))
res.append(("no renewal request at all", not any(r[1] == "POST" for r in REQS), ""))
lg = log()
res.append(("token never in the log", "fresh-at" not in lg and "fresh-rt" not in lg, ""))
u.PostMessageW(u.FindWindowW("ClaudeUsageWidgetHost", None), 0x10, 0, 0)
try:
    p.wait(6)
except subprocess.TimeoutExpired:
    p.kill()
srv.shutdown()
for n, ok, d in res:
    print(("PASS " if ok else "FAIL ") + n + (f"  [{d}]" if d else ""))
print(f"{sum(ok for _, ok, _ in res)}/{len(res)} passed; files in {tmp}")
