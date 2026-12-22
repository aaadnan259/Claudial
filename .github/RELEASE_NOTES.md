## What's new in v1.2.1
- **Alerts on macOS.** Notifications at 75% and 90%, when a limit resets, and when you're on pace to hit 100%, as on Windows and Linux. Turn them on with **Allow…** in the card's settings (⚙); macOS then asks once.
- **Clearer alerts everywhere.** A jump past both thresholds shows one alert, not two. Alerts never fire on old data, and they round like the card, so they never say 100% before you reach the limit.
- **"Sign-in ended" instead of "Sign-in expired" (Windows and Linux).** When Claude Code's sign-in has ended, the card says so and tells you how to `/login` again. Claudial no longer sends a request with an empty sign-in.
- **Windows:** the app now starts on PCs without the Visual C++ Redistributable.
- **Linux:** the `.deb` now asks for Ubuntu 24.04, Debian 13 or newer, so `apt` won't install it where it can't run. Without `XDG_RUNTIME_DIR`, Claudial keeps its files in a private folder instead of `/tmp`, and app-menu entries work from folders with spaces in their names.

## Downloads
- **Windows 11**: `Claudial-v1.2.1-windows-x64.exe`
- **macOS 14 or later** (Apple Silicon and Intel): `Claudial-v1.2.1-macOS-universal.dmg`
- **Linux** (GTK 4): `Claudial-v1.2.1-linux-x64.deb` or `Claudial-v1.2.1-linux-x64.tar.gz`

Each file has a `.sha256` file with the same name next to it (see "Check the download" below).

## Before you start (both platforms)
Claudial (formerly Claude Usage Widget) uses **Claude Code**'s sign-in and never asks for your password. If you haven't signed in to Claude Code: open a terminal (Terminal on macOS), run `claude`, and type `/login`. Signing in to the Claude desktop app isn't enough. Full steps: [Before you start](https://github.com/aaadnan259/Claudial#before-you-start).

## Windows: install
1. Download the `.exe`.
2. In File Explorer, right-click an empty spot in its folder → **Open in Terminal**, and run (with your file's name):
   `.\Claudial-v1.2.1-windows-x64.exe --install`
3. If Windows shows **"Windows protected your PC"**, click **More info → Run anyway**. The app isn't code-signed.

It installs to `%LOCALAPPDATA%\Programs\Claudial`, adds Start menu and Desktop shortcuts, turns on Start with Windows and starts. To update, run the new file with `--install` the same way: it replaces the running copy and keeps your settings. Updating from Claude Usage Widget works the same way.

## macOS: first launch
This build is not signed with an Apple Developer ID and not notarized, so macOS blocks it the first time. You need to allow it once for each new version.
1. Open the DMG and drag Claudial onto Applications (updating: first quit Claudial from ⚙ → **Quit**, then choose **Replace**).
2. Allow it:
   - **macOS 15 Sequoia and later:** open it, close the warning, then go to **System Settings → Privacy & Security**, find the Claudial message and click **Open Anyway**.
   - **macOS 14 Sonoma:** Control-click the app in Applications, choose **Open**, then **Open** again.
3. If macOS asks whether "security" may access "Claude Code-credentials", choose **Always Allow**: that's Claudial reading Claude Code's sign-in.
4. To start it when you log in, turn on **Launch at login** in the card's settings (⚙).

Please don't turn off Gatekeeper. More: [Install on macOS](https://github.com/aaadnan259/Claudial#install-on-macos).

## Linux: install
- **Ubuntu 24.04+ / Debian 13+:** `sudo apt install ./Claudial-v1.2.1-linux-x64.deb`
- **Any distro:** extract the `.tar.gz` and run `./claudial --install`. No sudo needed.

On GNOME, if the card opens in the middle of the screen, turn the extension on with `gnome-extensions enable claudial@aaadnan259.github.io`. If it stays off, run `gsettings set org.gnome.shell disable-user-extensions false`. More: [Install on Linux](https://github.com/aaadnan259/Claudial#install-on-linux).

## Check the download (optional)
Put the `.sha256` file next to the download, then in that folder:
- **Windows** (PowerShell; prints `True`):
  `(Get-FileHash .\Claudial-v1.2.1-windows-x64.exe).Hash -eq (Get-Content .\Claudial-v1.2.1-windows-x64.exe.sha256).Split(' ')[0]`
- **macOS** (Terminal; prints `<file name>: OK`):
  `shasum -a 256 -c Claudial-v1.2.1-macOS-universal.dmg.sha256`
- **Linux** (Terminal): `sha256sum -c Claudial-v1.2.1-linux-x64.deb.sha256`
