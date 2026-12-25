<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/icon-dark.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/icon-light.png">
    <img src="docs/images/icon-dark.png" width="96" alt="Claudial app icon">
  </picture>
</p>

<h1 align="center">Claudial</h1>

<p align="center">
  <b>Your Claude plan limits, always in view.</b><br>
  A native desktop monitor for <b>Windows 11</b>, <b>macOS</b>, and <b>Linux</b> that shows how much of your<br>
  <b>5-hour session</b> and <b>weekly</b> limit you've used, live, with a pace forecast.
</p>

<p align="center">
  Track your Claude and Claude Code usage and get a warning before you hit a rate limit.<br>
  Free and open source. Works with <b>Claude Pro</b> and <b>Max</b>, using the sign-in from <a href="#before-you-start">Claude Code</a>.
</p>

<p align="center">
  <b>Download:</b>
  <a href="#install-on-windows">Windows 11</a> &nbsp;·&nbsp;
  <a href="#install-on-macos">macOS 14+</a> &nbsp;·&nbsp;
  <a href="#install-on-linux">Linux</a>
</p>

<p align="center">
  <a href="#install-on-windows"><img src="https://img.shields.io/badge/Windows_11-Native_Rust_%C2%B7_~1.4_MB-0078D4?style=flat-square&logo=windows11&logoColor=white" alt="Windows 11 · Native Rust ~1.4 MB"></a>
  <a href="#install-on-macos"><img src="https://img.shields.io/badge/macOS_14%2B-Native_Swift_%C2%B7_Universal-111111?style=flat-square&logo=apple&logoColor=white" alt="macOS 14+ · Native Swift Universal"></a>
  <a href="#install-on-linux"><img src="https://img.shields.io/badge/Linux-Native_Rust_%C2%B7_GTK4_%C2%B7_~2.6_MB-E95420?style=flat-square&logo=linux&logoColor=white" alt="Linux · Native Rust GTK4 ~2.6 MB"></a>
  <a href="https://github.com/aaadnan259/Claudial/actions/workflows/windows.yml"><img src="https://img.shields.io/github/actions/workflow/status/aaadnan259/Claudial/windows.yml?style=flat-square&label=Windows%20build" alt="Windows build"></a>
  <a href="https://github.com/aaadnan259/Claudial/actions/workflows/macos.yml"><img src="https://img.shields.io/github/actions/workflow/status/aaadnan259/Claudial/macos.yml?style=flat-square&label=macOS%20build" alt="macOS build"></a>
  <a href="https://github.com/aaadnan259/Claudial/actions/workflows/linux.yml"><img src="https://img.shields.io/github/actions/workflow/status/aaadnan259/Claudial/linux.yml?style=flat-square&label=Linux%20build" alt="Linux build"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/License-MIT-2ea44f?style=flat-square" alt="MIT License"></a>
</p>

<p align="center">
  <a href="#what-it-does">What it does</a> &nbsp;·&nbsp;
  <a href="#before-you-start">Before you start</a> &nbsp;·&nbsp;
  <a href="#install-on-windows">Windows</a> &nbsp;·&nbsp;
  <a href="#install-on-macos">macOS</a> &nbsp;·&nbsp;
  <a href="#install-on-linux">Linux</a> &nbsp;·&nbsp;
  <a href="#using-claudial">Using it</a> &nbsp;·&nbsp;
  <a href="#settings">Settings</a> &nbsp;·&nbsp;
  <a href="#troubleshooting">Troubleshooting</a> &nbsp;·&nbsp;
  <a href="#privacy-and-security">Privacy</a>
</p>

<br>

https://github.com/user-attachments/assets/57eb91d3-926c-4df7-82e0-8ab99948a90d

<br>

<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/windows/card-rings.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/windows/card-rings-light.png">
    <img src="docs/images/windows/card-rings.png" width="260" alt="Claudial details card on Windows: session and weekly rings, pace forecast, 5-hour timeline, and Claude Code activity">
  </picture>
  &nbsp;&nbsp;
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/macos/card-rings.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/macos/card-rings-light.png">
    <img src="docs/images/macos/card-rings.png" width="260" alt="Claudial details card on macOS">
  </picture>
  &nbsp;&nbsp;
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/linux/card-rings.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/linux/card-rings-light.png">
    <img src="docs/images/linux/card-rings.png" width="260" alt="Claudial details card on Linux">
  </picture>
  <br>
  <sub>The details card on Windows 11 (left), macOS (middle), and Linux (right). Click the pill or top-bar ring to open it. Demo numbers shown.</sub>
</p>

<p align="center">
  <img src="docs/images/windows/pill.png" width="207" alt="The Claudial pill above the Windows taskbar">
  <br>
  <sub>On Windows a small glass pill sits above your taskbar; on a Mac it's a ring and percentage in the menu bar.</sub>
</p>

---

## What it does

If you use **Claude Pro** or **Claude Max**, your plan has two usage limits: a rolling **5-hour session** limit and a **weekly** limit. Normally you have to open Claude's settings page to check them. **Claudial** keeps both numbers quietly on your screen so you never hit a limit by surprise.

| Feature | What you get |
|---|---|
| **Live session & weekly %** | The exact same numbers as Claude's own usage screen, with countdowns showing when each limit resets. |
| **Colors by usage** | Calm teal while you have room, **amber at 75%**, and **red at 90%**. |
| **Pace forecast** | Tells you *"At this pace, limit in ~1h 30m"*, estimated from your last 30 minutes of use, alongside a 5-hour timeline. |
| **Shows when data is old** | If you're offline or signed out, the numbers turn **grey with an amber dot** instead of pretending old numbers are live. |
| **Local Claude Code activity** | Estimates tokens used today, over 7 days, tokens/min right now, and a 4-week hourly activity heatmap, all read from this computer's Claude Code logs. |
| **Helpful alerts** | Optional desktop notifications at 75% and 90%, when a limit resets, and when you're on pace to hit 100%. |
| **Light and dark** | Follows your system theme (or lock Light/Dark), including a choice between **Dark Glass** and **Warm Light** app icons. |
| **Small and fast** | Built natively: a single **~1.4 MB** program on Windows (Rust/Direct2D), a zero-dependency **Swift/SwiftUI** app on macOS, and a single **~2.6 MB** Rust/GTK4 binary on Linux. |

<p align="center">
  <img src="docs/images/windows/pill-states.png" width="540" alt="The Windows pill at 52% (teal), 80% (amber), and 93% (red)">
  <br>
  <sub>Windows pill at 52% (teal), 80% (amber), and 93% (red).</sub>
</p>

<p align="center">
  <img src="docs/images/macos/menubar-states.png" width="540" alt="The Mac menu bar item at 52%, 80%, 93%, stale, and first-run states">
  <br>
  <sub>macOS menu bar ring across usage states, out-of-date indicator (amber dot), and first-run setup prompts.</sub>
</p>

### Windows, macOS & Linux at a glance

| | Windows | macOS | Linux |
|---|---|---|---|
| **Where it lives** | Floating glass pill above the taskbar + system tray icon | Ring and percentage in the top menu bar | Ring and percentage in the top bar (StatusNotifierItem / AppIndicator) |
| **Requires** | Windows 11 | macOS 14 Sonoma or later (Intel & Apple Silicon) | GTK 4.10+ and glibc 2.39+ (Ubuntu 24.04, Debian 13, Fedora 40 or newer), Wayland or X11 (GNOME, KDE Plasma, XFCE, Sway/Waybar, etc.) |
| **Details card** | Rings or bars, pace forecast, 5-hour timeline, activity stats, heatmap, settings | Identical card in native macOS popover glass | Identical card in native GTK4 + Cairo rounded glass |
| **Start at login** | Yes (*Start with Windows*, on by default) | Yes (*Launch at login*, turn on in Settings) | Yes (*Start at login* via XDG autostart; enabled by `--install`) |
| **Alerts** | Yes (thresholds, pace, reset) | Yes (thresholds, pace, reset), once you allow notifications in Settings | Yes (thresholds, pace, reset via desktop notifications) |
| **Auth handling** | Reads & refreshes `.credentials.json` | Strictly read-only (Keychain → `.credentials.json`) | Strictly read-only (`.credentials.json`) |

---

## Before you start

Claudial has **no login screen of its own** and **never asks for your password**. Instead, it borrows the existing sign-in from **Claude Code** (Anthropic's official terminal tool). You only need to sign in once:

> [!IMPORTANT]
> **Signing in to the Claude Desktop app isn't enough.** The desktop app keeps its sign-in private, so Claudial can't read it. Follow the 4 quick steps below to sign in to Claude Code once.

1. **Install Claude Code** using [Anthropic's official setup guide](https://docs.anthropic.com/en/docs/claude-code).
2. **Open a terminal** *(the plain window where you type commands instead of clicking)*:
   - **Windows:** Click **Start**, type **Terminal**, and open it (PowerShell or Command Prompt also work).
   - **macOS:** Open **Terminal** from *Applications → Utilities*, or press `⌘Space` and search for **Terminal**.
   - **Linux:** Open your terminal app (or press `Ctrl+Alt+T` on Ubuntu/GNOME).
3. Type `claude` and press **Enter**.
4. If it asks you to sign in, type `/login` and press **Enter**. Your browser will open. Sign in to your Claude account and approve access, then type `/exit` and close the terminal.

If Claudial is already running, your numbers appear automatically within a few seconds, with no restart needed. Until you finish this step, the card displays these instructions with **Check again** and **Setup guide** buttons.

<details>
<summary>See what the first-run setup card looks like</summary>
<br>
<p align="center">
  <img src="docs/images/windows/first-run-setup.png" width="230" alt="First-run setup screen on Windows">
  &nbsp;&nbsp;
  <img src="docs/images/macos/first-run-setup.png" width="230" alt="First-run setup screen on macOS">
  &nbsp;&nbsp;
  <img src="docs/images/linux/first-run-setup.png" width="230" alt="First-run setup screen on Linux">
  <br>
  <sub>Before signing in: Windows (left), macOS (middle), and Linux (right).</sub>
</p>
</details>

---

## Install on Windows

1. Go to the **[Releases page](https://github.com/aaadnan259/Claudial/releases)** and download `Claudial-vX.Y.Z-windows-x64.exe`.
2. Open **Terminal / PowerShell** in your Downloads folder *(right-click an empty spot in the folder → **Open in Terminal**)* and run:
   ```powershell
   .\Claudial-vX.Y.Z-windows-x64.exe --install
   ```
3. If Windows shows **"Windows protected your PC"**, click **More info → Run anyway**. *(Claudial isn't code-signed, so Windows SmartScreen shows this warning on first run.)*

The installer copies Claudial to `%LOCALAPPDATA%\Programs\Claudial`, adds **Claudial** to your Start Menu and Desktop, turns on **Start with Windows**, and launches it right away. From then on, open it from the Start Menu like any normal app. Clicking it while it's already running opens the details card.

**Updating?** Download the new file and run it with `--install` the same way. It replaces the running copy and keeps your settings. From v1.4.0, updates also leave your Desktop shortcut and **Start with Windows** choices alone.

**Updating from Claude Usage Widget?** Run the new file with `--install` the same way. It closes the old one, copies your settings and history from `%APPDATA%\ClaudeUsageWidget` to `%APPDATA%\Claudial`, replaces the old shortcuts and the Start-with-Windows entry, and leaves the old program folder (`%LOCALAPPDATA%\Programs\ClaudeUsageWidget`) for you to delete.

<details>
<summary><b>More Windows options:</b> verify SHA-256 checksum, build from source, or uninstall</summary>

#### Verify your download (optional)
Download the matching `.sha256` file from Releases into the same folder and run this in PowerShell. It prints `True` if the file matches what was published:
```powershell
(Get-FileHash .\Claudial-vX.Y.Z-windows-x64.exe).Hash -eq (Get-Content .\Claudial-vX.Y.Z-windows-x64.exe.sha256).Split(' ')[0]
```

#### Build from source
Requires [Rust](https://rustup.rs/) and the Visual Studio C++ Build Tools:
```powershell
git clone https://github.com/aaadnan259/Claudial.git
cd Claudial\rust
cargo build --release
.\target\release\Claudial.exe --install
```
To update later: `git pull`, `cargo build --release`, and run `--install` again. It replaces the running copy automatically.

#### Install without any messages (v1.4.0 or later)
For scripts: `--install --quiet` and `--uninstall --quiet` show no message boxes. The exit code is `0` if it worked and `1` if it didn't; `%APPDATA%\Claudial\widget.log` says why.

#### Uninstall (Windows)
**v1.4.0 or later:** open Windows **Settings → Apps → Installed apps**, find **Claudial**, and choose **⋯ → Uninstall**. It closes Claudial and removes the program, its shortcuts and the Start-with-Windows entry.

**v1.3.0 or older:**
1. Quit Claudial: right-click the pill or system tray icon → **Quit**.
2. Remove shortcuts and the Start-with-Windows entry:
   ```powershell
   & "$env:LOCALAPPDATA\Programs\Claudial\Claudial.exe" --uninstall
   ```
3. Delete `%LOCALAPPDATA%\Programs\Claudial`.

Your settings and history stay. To erase them too, delete `%APPDATA%\Claudial`.

</details>

---

## Install on macOS

1. Download the universal `.dmg` from the **[Releases page](https://github.com/aaadnan259/Claudial/releases)**.
2. Open the DMG and drag **Claudial** into your **Applications** folder.
3. Open **Claudial** from Applications. Because it isn't notarized by Apple, allow it once per version:
   - **macOS 15 Sequoia:** Close the warning → open **System Settings → Privacy & Security** → scroll to the message about Claudial → click **Open Anyway**.
   - **macOS 14 Sonoma:** Control-click **Claudial** in Applications → click **Open** → click **Open** again.
4. A ring and percentage appear in your menu bar. Click it for the details card, and click **⚙** if you'd like to turn on **Launch at login**.

**Updating from Claude Usage Widget?** Quit it and move `ClaudeUsageWidget.app` to the Bin. Claudial copies your settings and history over when it first starts. Then check **Launch at login** in its settings (turn it off and on again if it doesn't start at your next login).

> [!NOTE]
> **Keychain prompt:** macOS may ask whether **"security"** can access **"Claude Code-credentials"** in your Keychain. That's macOS asking permission for Claudial to read your Claude Code sign-in. Choose **Always Allow** so it doesn't ask again. *(Please don't disable Gatekeeper globally. It isn't needed.)*

<details>
<summary><b>More macOS options:</b> verify SHA-256 checksum, CLI diagnostics, or uninstall</summary>

#### Verify your download (optional)
Put the matching `.sha256` file next to the DMG and run in Terminal. It prints `OK` if verified:
```bash
shasum -a 256 -c Claudial-vX.Y.Z-macOS-universal.dmg.sha256
```

#### Diagnose from Terminal (optional)
Reports where your sign-in was found *(never prints your token)* and prints your live numbers:
```bash
/Applications/Claudial.app/Contents/MacOS/Claudial --diagnose
```

#### Uninstall (macOS)
Click the menu bar ring → **⚙** → turn off **Launch at login** (if enabled) → **Quit**. Drag **Claudial** from Applications to the Trash, and optionally remove `~/Library/Application Support/Claudial`.

</details>

---

## Install on Linux

**Option A: Ubuntu 24.04+ / Debian 13+ (`.deb` package):**
1. Download `Claudial-vX.Y.Z-linux-x64.deb` from the **[Releases page](https://github.com/aaadnan259/Claudial/releases)**.
2. Install it:
   ```bash
   sudo apt install ./Claudial-vX.Y.Z-linux-x64.deb
   ```
3. Launch **Claudial** from your application menu (or run `claudial` in a terminal). A ring and percentage appear in your top bar. Click it for the details card, and click **⚙** to toggle **Start at login** or **Weekly % in top bar**.

**Option B: Any Linux distro (`.tar.gz` self-installer, no sudo needed):**

This option needs `curl`, which Ubuntu Desktop doesn't include. If `curl --version` isn't found, install it first (on Ubuntu or Debian: `sudo apt install curl`). The `.deb` package does this for you.

1. Download `Claudial-vX.Y.Z-linux-x64.tar.gz` from **[Releases](https://github.com/aaadnan259/Claudial/releases)**, extract it, and run:
   ```bash
   ./claudial --install
   ```
   This installs `claudial` to `~/.local/bin/claudial`, adds **Claudial** to your app menu with Dark/Light icons, turns on **Start at login**, and launches it right away.

> [!NOTE]
> **Top-bar icon & drop-down popover on GNOME:** On GNOME (Ubuntu, Fedora, Debian, Arch; GNOME 45–51), `--install` and the `.deb` package include Claudial's native GNOME Shell companion extension (`claudial@aaadnan259.github.io`) so **single left-click** on the top-bar ring drops the details card straight down from the top bar (like on macOS) and **right-click** opens the quick menu. On KDE Plasma, XFCE, Cinnamon, and Sway/Waybar, Claudial uses `StatusNotifierItem` automatically with zero setup.
>
> **If the card opens in the middle of the screen instead of dropping down,** the extension isn't running. Turn it on with:
>
> ```bash
> gnome-extensions enable claudial@aaadnan259.github.io
> ```
>
> Check that it says `State: ACTIVE` with `gnome-extensions info claudial@aaadnan259.github.io`. If it stays `INITIALIZED`, user extensions may be switched off. Turn them on with `gsettings set org.gnome.shell disable-user-extensions false`. You may need to log out and back in once.

<details>
<summary><b>More Linux options:</b> verify SHA-256 checksum, CLI diagnostics, build from source, or uninstall</summary>

#### Verify your download (optional)
Put the matching `.sha256` file next to the `.deb` or `.tar.gz` and run:
```bash
sha256sum -c Claudial-vX.Y.Z-linux-x64.deb.sha256
```

#### Diagnose from a terminal (optional)
Reports where your sign-in was found *(never prints your token)* and prints your live numbers:
```bash
claudial --diagnose
```

#### Build from source
Requires [Rust](https://rustup.rs/) and GTK 4 development headers (`sudo apt install libgtk-4-dev` on Ubuntu/Debian, or `gtk4-devel` on Fedora):
```bash
git clone https://github.com/aaadnan259/Claudial.git
cd Claudial/linux
cargo build --release
./target/release/claudial --install
```

#### Uninstall (Linux)
- If installed with `--install`: run `claudial --uninstall`.
- If installed via `.deb`: run `sudo apt remove claudial`.
- To also erase settings and history, delete `~/.config/Claudial`.

</details>

---

## Using Claudial

### Everyday controls

<table>
  <tr>
    <td width="46%" valign="top" align="center">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="docs/images/windows/card-bars.png">
        <source media="(prefers-color-scheme: light)" srcset="docs/images/windows/card-bars-light.png">
        <img src="docs/images/windows/card-bars.png" width="300" alt="Claudial details card in bars view">
      </picture>
      <br><sub>Bars view (toggle between Rings and Bars at the top right)</sub>
    </td>
    <td width="54%" valign="top">

**Opening & closing the card**
- **Windows:** Click the glass pill, its taskbar button, or the system tray icon. Click outside or press **Esc** to close.
- **macOS:** Click the ring in the menu bar. Click outside, click the ring again, or press **Esc** to close.
- **Linux:** Click the ring in the top bar. On GNOME it drops down below the ring, like on macOS; on other desktops it opens the floating card window. Click outside or press **Esc** to close.

**Moving & quick menus**
- **Drag the pill (Windows):** Move it anywhere on screen, even onto the taskbar. It remembers its spot.
- **Right-click** the pill (Windows), the card (macOS & Linux), or the top-bar icon (Linux) for **Refresh now**, **Open data folder**, **Quit**, and (on Windows) pill style or position reset.

**Inside the details card**
- **Rings / Bars button** (top right) switches the layout style.
- **⚙** opens Settings.
- **‹ ›** browses your activity heatmap back up to **4 weeks**; hover any square for its numbers.
- **↻** *(or `⌘R` on macOS, `Ctrl+R` on Linux)* refreshes now.
- **Smart auto-hide (Windows):** By default, the pill appears while you're using Claude and hides 5 minutes after you stop. Alerts and the tray icon stay active. *(On very short Mac screens, the activity section folds away automatically so the card fits comfortably.)*

  </td>
  </tr>
</table>

### What the numbers mean

- **Session (5-hour):** How much of your current 5-hour allowance you've used. The 5-hour window starts with your first message and resets 5 hours later.
- **Weekly:** How much of your 7-day allowance you've used, and when it resets.
- **Account-wide vs. this computer:** Your **Session %** and **Weekly %** come straight from Anthropic and cover your **entire Claude account** (claude.ai in browsers, desktop/mobile apps, and Claude Code on every machine). The **Claude Code activity** section (tokens today, 7-day total, tokens/min, heatmap) is counted **only from this computer's local Claude Code logs** and is a personal estimate, not Anthropic's billing figure. That's why percentages can rise while local activity stays flat if you used Claude on another device.
- **5-hour timeline:** The **solid line** is measured history; the **dashed line** is a pace projection (never a measurement).
- **Grey numbers with an amber dot:** The last values Claudial knew when it couldn't refresh. Hover the pill (Windows) or check the bottom line of the card (macOS) to see why.

---

## Settings

Click **⚙** in the card to customize Claudial:

| Setting | Windows | macOS | Linux | Details |
|---|:---:|:---:|:---:|---|
| **Theme** | Yes | Yes | Yes | Auto (follow OS), Dark, or Light |
| **App icon** | Yes | Yes | Yes | **Dark Glass** (default) or **Warm Light**, independent of app theme |
| **Refresh interval** | Yes | Yes | Yes | Every 30 s to 5 min *(2 min default)* |
| **Start / Launch at login** | Yes | Yes | Yes | On by default on Windows & Linux `--install`; opt-in on macOS |
| **Pill style & visibility** | Yes | - | - | Bars, ring, or text · Fade when idle · Show only while using Claude · Hide during fullscreen · Taskbar button with progress |
| **Alerts** | Yes | Yes | Yes | Notify at 75% and 90%, on limit reset, and when on pace to hit 100%. On macOS, click **Allow…** in Settings first |
| **Top bar & model limits** | - | Yes | Yes | Show weekly % next to session % in top bar · Show per-model weekly limits |

<details>
<summary><b>Settings screenshots & where files are saved</b></summary>
<br>
<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/windows/card-settings.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/windows/card-settings-light.png">
    <img src="docs/images/windows/card-settings.png" width="235" alt="Settings on Windows">
  </picture>
  &nbsp;&nbsp;
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/macos/card-settings.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/macos/card-settings-light.png">
    <img src="docs/images/macos/card-settings.png" width="235" alt="Settings on macOS">
  </picture>
  &nbsp;&nbsp;
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="docs/images/linux/card-settings.png">
    <source media="(prefers-color-scheme: light)" srcset="docs/images/linux/card-settings-light.png">
    <img src="docs/images/linux/card-settings.png" width="235" alt="Settings on Linux">
  </picture>
</p>

| File | Windows (`%APPDATA%\Claudial`) | macOS (`~/Library/Application Support/Claudial`) | Linux (`~/.config/Claudial`) |
|---|---|---|---|
| **Settings** | `config.json` | `config.json` | `config.json` |
| **Forecast history** | `history.jsonl` | `history.jsonl` | `history.jsonl` |
| **Diagnostic log** | `widget.log` | `widget.log` | `widget.log` |

</details>

---

## Troubleshooting

Still stuck, or found a bug? [Report a problem](https://github.com/aaadnan259/Claudial/issues/new/choose). Never post your Claude sign-in or tokens there.

<details>
<summary><b>Nothing appears after opening Claudial</b></summary>

- **Windows:** By default, the pill only shows while you're actively using Claude. Open it from the Start Menu or click the system tray icon to open the card. If it still doesn't appear, inspect `%APPDATA%\Claudial\widget.log`.
- **macOS:** Look for a small ring in the menu bar. On notched MacBooks with a crowded menu bar, it may sit behind the notch. Try closing a few menu bar items or using a menu bar manager.
- **Linux:** Look for the ring and percentage in your top bar. Launching `claudial` again while it's running immediately pops the card open. On vanilla GNOME without Ubuntu AppIndicators, install the *AppIndicator and KStatusNotifierItem Support* extension, or run `claudial --window` to inspect the card directly. Logs live in `~/.config/Claudial/widget.log`.

</details>

<details>
<summary><b>Numbers are grey with an amber dot</b></summary>

Claudial keeps your last known numbers visible while clearly marking them out of date. Hover the pill (Windows) or read the footer line in the card (macOS):

| Reason | What to do |
|---|---|
| **Offline / Can't reach Anthropic** | Check your internet connection. Otherwise do nothing. It retries at 10 s, 20 s, 40 s, and 80 s and recovers automatically. |
| **curl isn't installed** *(Linux)* | Install `curl` (on Ubuntu or Debian: `sudo apt install curl`). Numbers appear within two minutes. |
| **Sign-in expired** | Open a terminal and run `claude`. Claude Code renews its sign-in and Claudial picks it up automatically (run `/login` if Claude Code asks). |
| **Rate-limited, retrying** | Nothing needed. Anthropic asked it to slow down, so it backs off and retries safely. |
| **Not signed in** | Follow [Before you start](#before-you-start). Numbers appear within seconds of `/login`. |
| **Claude Code not set up** | Claude Code isn't installed yet. Follow [Before you start](#before-you-start). |
| **Unexpected response** | Anthropic returned an unfamiliar response format. Claudial keeps retrying; if it persists for over a day, check for an update. |
| **Keychain access denied** *(macOS)* | Click **Check again** in the card, then choose **Always Allow**. |

</details>

<details>
<summary><b>"Refresh now" seems to do nothing</b></summary>

Manual refreshes are spaced at least **20 seconds** apart and paused while rate-limited so clicking repeatedly can't worsen a rate limit. The next update happens automatically.

</details>

<details>
<summary><b>macOS: "The Keychain sign-in has no access token"</b></summary>

Open Terminal, run `claude`, and then `/login`. Signing in only through the Claude Desktop app does not create a Claude Code token.

</details>

<details>
<summary><b>macOS "can't be opened" or Windows "Windows protected your PC"</b></summary>

Both builds are currently unsigned / unnotarized, triggering Gatekeeper (macOS) or SmartScreen (Windows). Follow step 3 under [Install on Windows](#install-on-windows) or [Install on macOS](#install-on-macos).

</details>

---

## Privacy and security

- **Only talks to Anthropic over HTTPS**, using your existing Claude Code sign-in:
  - `api.anthropic.com`: fetches your usage numbers (Windows, macOS, and Linux).
  - `console.anthropic.com` (and `platform.claude.com` as fallback): **Windows only**, to refresh an expired OAuth sign-in the same way Claude Code does. The macOS and Linux apps are strictly read-only and never modify or renew your token.
- **No analytics, no tracking, no third-party servers.** None of the three apps follows HTTP redirects, so credentials can never be forwarded elsewhere.
- **Your token** is never written to logs, shown on screen, or passed on a command line.
- **Your password** is never asked for.
- **On macOS**, Keychain access is strictly **read-only**.
- **Local-only activity:** Claude Code logs (`~/.claude/projects`, respecting `CLAUDE_CONFIG_DIR`) are read locally and never leave your computer. *(Note: on macOS, apps launched from Finder don't inherit shell profile variables like `CLAUDE_CONFIG_DIR`.)*

> [!NOTE]
> **Not an official Anthropic product.** Claudial uses the same usage endpoint as Claude Code's `/usage` command. Because Anthropic does not publicly document this endpoint, an upstream change could temporarily break fetching until Claudial is updated.

---

## How it works

```mermaid
flowchart LR
    CC["Claude Code<br/>(signed in once)"] -- "sign-in token" --> W["Claudial"]
    W -- "every 2 minutes" --> API["api.anthropic.com<br/>usage endpoint"]
    API -- "session % · weekly % · reset times" --> W
    LOGS["Claude Code logs<br/>~/.claude/projects"] -. "local activity" .-> W
    W --> UI["Glass pill & card<br/>or menu bar"]
    W --> H["history.jsonl<br/>(pace forecast)"]
```

- **Polling & recovery:** Usage is polled every 2 minutes by default, with exponential backoff on rate limits, quick retries when offline, and an immediate refresh upon waking from sleep.
- **Pace forecast:** Fits a line to your last 30 minutes of usage and pauses automatically whenever data goes stale.
- **Size and speed:** Windows renders with Direct2D over Windows 11 acrylic glass in a single **~1.4 MB** executable (measured idle: 12–17 MB of private memory, 0.5–2% of one CPU core). macOS is a pure **Swift / SwiftUI / AppKit** universal app with zero external dependencies.

---

## For developers

<details>
<summary><b>Build, demo switches & mock-network tests</b></summary>

**Windows app (`rust/`, requires Rust + VS C++ Build Tools)**
```powershell
cd rust
cargo build --release
cargo test
.\target\release\Claudial.exe --demo      # fake numbers; never writes settings
```
Demo environment switches: `CUW_DEMO_OFFLINE=1` (goes stale after 25 s), `CUW_DEMO_STILL=1` (freezes values), `CUW_DEMO_SCENARIO=warn|crit|pending` (80%, 93%, or "reset · updating"), and `setup|signin|expired` (first-run screens; `denied` also supported on macOS).

Run end-to-end mock network tests *(quit the installed widget first)*:
```powershell
python rust\scripts\mock_network_test.py rust\target\release\Claudial.exe
```
Test the installer in a temporary folder (CI also runs it with `--real`, which does real installs):
```powershell
python rust\scripts\install_test.py rust\target\release\Claudial.exe
```

**macOS app (`macos/`, requires Xcode or Command Line Tools)**
```bash
cd macos
swift test
swift run ClaudeUsageWidget --demo   # the SwiftPM product keeps its old name
bash scripts/build_app.sh 0.1.0 && bash scripts/make_dmg.sh 0.1.0
```

**Linux app (`linux/`, requires Rust + `libgtk-4-dev`)**
```bash
cd linux
cargo test
cargo build --release
./target/release/claudial --demo --window
./target/release/claudial --snapshot /tmp/claudial-snaps
python3 scripts/mock_network_test.py target/release/claudial
bash scripts/make_tarball.sh 1.4.2 x64 && bash scripts/make_deb.sh 1.4.2 x64
```

**Icons (`assets/` & `macos/scripts/`)**
```powershell
python assets\make_icon.py      # generates app-dark.ico, app-light.ico, and docs PNGs (requires Pillow)
swift macos/scripts/make_icon.swift dark build/AppIcon-Dark.iconset   # on a Mac; build_app.sh runs it
```

</details>

<details>
<summary><b>Cross-platform parity, CI & release pipeline</b></summary>

- **Parity fixtures:** `shared/fixtures/parity_cases.json` defines rounding, time formatting, staleness rules, and forecast wording checked by `rust/`, `macos/`, and `linux/` tests so all three platforms never drift apart. Change shared rules there first.
- **CI workflows:** `.github/workflows/windows.yml` runs `cargo test`, a release build, and a real install, update and uninstall; `.github/workflows/macos.yml` runs `swift test`, verifies universal `arm64` + `x86_64` binaries and macOS 14 minimum, and builds an ad-hoc signed DMG; `.github/workflows/linux.yml` runs `cargo test`, `mock_network_test.py`, and builds `.tar.gz` and `.deb` packages.
- **Releases:** Pushing a `v*` tag (matching `rust/Cargo.toml` and `linux/Cargo.toml`) uploads all platform artifacts and `.sha256` checksums to a **draft** GitHub Release (nothing goes public until manually published). No Apple Developer secrets are required.

</details>

<details>
<summary><b>Project layout & architecture docs</b></summary>

```text
rust/                       Windows app (native Rust)
  src/main.rs                 entry point: single instance, --demo, --install, --uninstall
  src/app.rs                  windows, timers, menus, card & icon-theme wiring
  src/model.rs                freshness, forecast, timeline (pure, tested)
  src/data/                   usage client, history/forecast, Claude Code log scanner
  src/ui/                     Direct2D drawing: pill, card, settings, theme, animation
  src/alerts.rs               threshold, reset, and pace notifications
  src/install.rs              install, update, uninstall & content-hashed shortcut icon switching
macos/                      macOS menu bar app (native Swift / SwiftUI)
  Sources/UsageCore/          shared logic mirroring rust/src/model.rs and data/
  Sources/ClaudeUsageWidget/  the app: menu bar, details card, settings, Keychain sign-in
  scripts/                    .app bundler, DMG builder, and dual-theme icon generator
linux/                      Linux top-bar & card app (native Rust / GTK4 / Cairo / zbus)
  src/                        core model/data/alerts, D-Bus tray/notifications/portal, GTK4/Cairo card
  scripts/                    .tar.gz & .deb packagers and end-to-end mock-network tests
shared/fixtures/            cross-platform parity test fixtures
assets/                     Dark Glass & Warm Light icons + generator script
docs/                       architecture and screenshots
.github/workflows/          CI for Windows, macOS, and Linux
```

Further reading: [docs/ARCHITECTURE.md](docs/ARCHITECTURE.md).

</details>

---

## License

[MIT](LICENSE). Not affiliated with or endorsed by Anthropic. *"Claude"* and *"Claude Code"* are trademarks of Anthropic, used here solely to describe compatibility.

<p align="center"><sub>Screenshots use demo numbers and synthetic activity data.</sub></p>
