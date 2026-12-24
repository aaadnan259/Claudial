"""Installs, updates and uninstalls Claudial, checking exit codes and what's left behind.

Run: python rust/scripts/install_test.py <exe>
Everything goes in a temporary folder: no registry, no real shortcuts, no running widget.

With --real it does real installs for this Windows user instead (registry, Start menu,
Desktop, running app). That would replace and then remove your own copy, so it only runs on
GitHub Actions.
"""
import ctypes, glob, os, shutil, subprocess, sys, tempfile, time, winreg

exe = os.path.abspath(sys.argv[1])
real = "--real" in sys.argv
if real and os.environ.get("GITHUB_ACTIONS") != "true":
    sys.exit("--real would replace your own installed Claudial: it only runs on GitHub Actions")

CV = r"Software\Microsoft\Windows\CurrentVersion"
ENTRY = CV + r"\Uninstall\Claudial"
RUN = (CV + r"\Run", "ClaudeUsageWidget")
tmp = tempfile.mkdtemp(prefix="cuw-install-")
data = os.path.join(tmp, "data")
env = dict(os.environ, CUW_DATA_DIR=data, CLAUDE_CONFIG_DIR=os.path.join(tmp, "no-claude"))
env.pop("CUW_INSTALL_TEST", None)
res = []


def check(name, ok, info=""):
    res.append(bool(ok))
    print("PASS" if ok else "FAIL", name, info, flush=True)


def run(cmd):
    """Exit code. A message box would hang here, so the time limit also checks --quiet."""
    try:
        return subprocess.run(cmd, env=env, cwd=tmp, timeout=60).returncode
    except subprocess.TimeoutExpired:
        return "timed out"


def reg(path, name):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as k:
            return winreg.QueryValueEx(k, name)[0]
    except FileNotFoundError:
        return None


def wait(cond, seconds=20):
    end = time.time() + seconds
    while time.time() < end:
        if cond():
            return True
        time.sleep(0.25)
    return bool(cond())


def hold(path):
    """Open a file so that nobody else can replace it, as a locked program would be."""
    k = ctypes.WinDLL("kernel32", use_last_error=True)
    k.CreateFileW.restype = ctypes.c_void_p
    h = k.CreateFileW(ctypes.c_wchar_p(path), 0x80000000, 1, None, 3, 0, None)  # read, share read only
    assert h != ctypes.c_void_p(-1).value, ctypes.get_last_error()
    return lambda: k.CloseHandle(ctypes.c_void_p(h))


def host_pid():
    u = ctypes.WinDLL("user32")
    u.FindWindowW.restype = ctypes.c_void_p
    h = u.FindWindowW("ClaudeUsageWidgetHost", None)
    pid = ctypes.c_ulong(0)
    if h:
        u.GetWindowThreadProcessId(ctypes.c_void_p(h), ctypes.byref(pid))
    return pid.value


def leftovers():
    return glob.glob(os.path.join(os.environ["LOCALAPPDATA"], "Temp", "Claudial-uninstalled-*.exe"))


def in_a_folder():
    d = os.path.join(tmp, "app")
    env["CUW_INSTALL_TEST"] = d
    inst = os.path.join(d, "Claudial.exe")
    start, desk = (os.path.join(d, f"Claudial ({w}).lnk") for w in ("start", "desktop"))

    check("install: exit code 0", run([exe, "--install", "--quiet"]) == 0)
    check("install: program and both shortcuts", all(map(os.path.isfile, (inst, start, desk))))
    os.remove(desk)
    check("update: exit code 0", run([exe, "--install", "--quiet"]) == 0)
    check("update: a deleted Desktop shortcut stays deleted", os.path.isfile(start) and not os.path.exists(desk))

    release = hold(inst)
    code = run([exe, "--install", "--quiet"])
    release()
    check("program in use: exit code 1", code == 1, code)
    check("program in use: the old one is kept, no half copy",
          os.path.getsize(inst) == os.path.getsize(exe) and not os.path.exists(inst + ".new"))

    before = set(leftovers()) | set(glob.glob(os.path.join(tempfile.gettempdir(), "Claudial-uninstalled-*.exe")))
    check("uninstall by the installed copy: exit code 0", run([inst, "--uninstall", "--quiet"]) == 0)
    check("uninstall: the folder is gone", not os.path.exists(d))
    for f in set(glob.glob(os.path.join(tempfile.gettempdir(), "Claudial-uninstalled-*.exe"))) - before:
        os.remove(f)
    check("uninstall again: still exit code 0", run([exe, "--uninstall", "--quiet"]) == 0)


def for_this_user():
    d = os.path.join(os.environ["LOCALAPPDATA"], "Programs", "Claudial")
    inst = os.path.join(d, "Claudial.exe")
    folders = CV + r"\Explorer\Shell Folders"
    start = os.path.join(reg(folders, "Programs"), "Claudial.lnk")
    desk = os.path.join(reg(folders, "Desktop"), "Claudial.lnk")
    assert not os.path.exists(d) and not reg(ENTRY, "DisplayName"), "Claudial is already installed here"
    state = os.path.join(data, "state.json")

    def first_install(label):
        check(f"{label}: exit code 0", run([exe, "--install", "--quiet"]) == 0)
        check(f"{label}: program and both shortcuts", all(map(os.path.isfile, (inst, start, desk))))
        check(f"{label}: starts with Windows", reg(*RUN) == f'"{inst}"', reg(*RUN))
        check(f"{label}: the app is running", wait(host_pid))

    def uninstall(label):
        cmd = reg(ENTRY, "QuietUninstallString")  # what WinGet runs
        check(f"{label}: exit code 0", run(cmd) == 0, cmd)
        check(f"{label}: app closed", not host_pid())
        check(f"{label}: program folder and shortcuts gone", not any(map(os.path.exists, (d, start, desk))))
        check(f"{label}: autostart and installed-apps entry gone", reg(*RUN) is None and reg(ENTRY, "DisplayName") is None)
        check(f"{label}: settings kept", os.path.isfile(state))

    first_install("install")
    version = subprocess.run(["powershell", "-NoProfile", "-Command", f"(Get-Item '{exe}').VersionInfo.ProductVersion"],
                             capture_output=True, text=True).stdout.strip()
    entry = {n: reg(ENTRY, n) for n in ("DisplayName", "DisplayVersion", "Publisher", "UninstallString", "EstimatedSize")}
    check("installed-apps entry", entry["DisplayName"] == "Claudial" and version and entry["DisplayVersion"] == version
          and entry["Publisher"] and entry["UninstallString"] == f'"{inst}" --uninstall' and entry["EstimatedSize"], entry)

    # Update from 1.3.0 (no installed-apps entry) by someone who removed both extras.
    check("the app saved its state", wait(lambda: os.path.isfile(state)))
    winreg.DeleteKey(winreg.HKEY_CURRENT_USER, ENTRY)
    with winreg.OpenKey(winreg.HKEY_CURRENT_USER, RUN[0], 0, winreg.KEY_SET_VALUE) as k:
        winreg.DeleteValue(k, RUN[1])
    os.remove(desk)
    old = host_pid()
    check("update: exit code 0", run([exe, "--install", "--quiet"]) == 0)
    check("update: the app restarted", wait(lambda: host_pid() not in (0, old)))
    time.sleep(3)  # the app itself turns on autostart on a first run: make sure it didn't now
    check("update: Desktop shortcut and autostart stay off", not os.path.exists(desk) and reg(*RUN) is None)
    check("update: Start menu shortcut and entry present", os.path.isfile(start) and reg(ENTRY, "DisplayName") == "Claudial")

    uninstall("uninstall")
    first_install("install again")
    check("install again: cleaned up after the uninstall", not leftovers(), leftovers())
    uninstall("uninstall again")


try:
    for_this_user() if real else in_a_folder()
finally:
    log = os.path.join(data, "widget.log")
    if not all(res) and os.path.isfile(log):
        print("--- widget.log\n" + open(log, encoding="utf-8").read())
    time.sleep(0.5)
    shutil.rmtree(tmp, ignore_errors=True)
print(f"{sum(res)}/{len(res)} passed")
sys.exit(0 if res and all(res) else 1)
