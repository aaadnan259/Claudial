# Claudial Architecture

Claudial is a native usage monitor for Claude Pro/Max plans on **Windows 11** (`rust/`), **macOS 14+** (`macos/`), and **Linux** (`linux/`). All three apps display the same 5-hour session and 7-day weekly limits, pace forecast, 5-hour timeline, and local Claude Code activity.

## Repository layout

```text
rust/                       Windows app (Direct2D + DirectWrite + DirectComposition + Win32)
  build.rs                  embeds Common Controls v6 manifest, icon resources (1=dark, 2=light), version info
  src/main.rs               DPI awareness, AUMID, single-instance mutex, CLI flags, crash restart
  src/app.rs                window coordination, 1 s tick, wake recovery, watchdog, menus, tray/taskbar updates
  src/config.rs             paths, legacy migration, type-checked config.json / state.json, rotating log
  src/model.rs              pure formatting, freshness, pace verdict, timeline, and view-model builder
  src/alerts.rs             threshold (75/90%), reset, and pace notifications
  src/install.rs            --install / --uninstall (--quiet), installed-apps entry, Start menu & Desktop shortcuts, hashed icon switching
  src/tray.rs, taskbar.rs   Shell_NotifyIcon tray + hidden taskbar proxy with ITaskbarList3 progress
  src/winutil.rs            monitors, DPI, fullscreen/active-app checks, autostart, native menus
  src/data/                 fetch.rs (curl OAuth/usage), history.rs (history.jsonl + OLS ETA), logs.rs (scanner)
  src/ui/                   gfx.rs (WARP D3D11/D2D/DComp), pill.rs, card.rs, card_extra.rs, anim.rs, theme.rs

macos/                      macOS 14+ universal menu bar app (SwiftUI + AppKit, zero dependencies)
  Sources/UsageCore/        pure logic mirroring rust/src/model.rs and data/ (Time, Format, Limits, History,
                            Model, ActivityScanner, Settings, SignIn, LoginItem, UsageEndpoint, KeychainNames)
  Sources/ClaudeUsageWidget/
    App/                    entry (--version, --diagnose, --demo, --snapshot, --window), MenuBarExtra
    Services/               UsageStore (poll loop), UsageClient (URLSession), CredentialReader, LogReader, Log
    Views/                  Card*.swift (360 pt popover card & settings), MenuBarIcon, Theme
    Platform/               AppIcon, CardWindow, Diagnostics, EscToClose, LoginItem, Snapshot
  scripts/                  build_app.sh (universal + ad-hoc sign), make_dmg.sh, make_icon.swift

linux/                      Linux native top-bar & card app (Rust + GTK4 + Cairo + zbus D-Bus)
  src/main.rs               CLI flags (--version, --diagnose, --demo, --window, --install, --uninstall, --snapshot)
  src/config.rs             XDG paths (~/.config/Claudial), legacy migration, config.json / state.json, rotating log
  src/model.rs, alerts.rs   pure view-model, freshness, forecast, timeline, and desktop alert deduplication
  src/data/                 fetch.rs (read-only curl), history.rs, logs.rs (Unix dev/ino tailing scanner)
  src/platform/             tray.rs (D-Bus SNI + XAyatanaLabel + dbusmenu), notify.rs, portal.rs (theme + logind wake),
                            single_instance.rs (Unix socket), autostart.rs, install.rs, diagnose.rs
  src/ui/                   canvas.rs (Cairo + PangoCairo), card.rs, card_extra.rs, tray_icon.rs, anim.rs, theme.rs, app.rs
  scripts/                  make_tarball.sh, make_deb.sh, mock_network_test.py

shared/fixtures/parity_cases.json   cross-platform rules checked by `rust/`, `macos/`, and `linux/` tests
assets/                     app-dark.ico, app-light.ico, make_icon.py (requires Pillow)
```

Change shared formatting, freshness, or verdict rules in `shared/fixtures/parity_cases.json` first, then update `rust/`, `macos/`, and `linux/`.

## Data flow

```mermaid
flowchart LR
  Creds["Claude Code sign-in<br/>(Keychain / .credentials.json)"] --> Fetch[Usage Poller]
  Fetch <-->|"HTTPS GET (every 2m)"| API["api.anthropic.com<br/>/api/oauth/usage"]
  Fetch --> Hist[(history.jsonl)]
  Logs["~/.claude/projects/**/*.jsonl"] --> Scan[Activity Scanner]
  Fetch & Hist & Scan --> Model[View Model & Freshness]
  Model --> UI["Pill / Menu Bar & Card"]
  Model --> Alerts["Desktop alerts"]
```

### Usage polling & auth
- **Endpoint:** `GET https://api.anthropic.com/api/oauth/usage` with `Authorization: Bearer <token>` and `anthropic-beta: oauth-2025-04-20`. This is an undocumented endpoint shared with Claude Code's `/usage`. Responses without any known window are treated as an error (`Unexpected response`) and never overwrite cached values with `0%`.
- **Windows auth (`rust/src/data/fetch.rs`):** Reads `~/.claude/.credentials.json` (respecting `CLAUDE_CONFIG_DIR`). When expired or on `401`, refreshes via `console.anthropic.com/v1/oauth/token` (fallback `platform.claude.com/v1/oauth/token`), re-reading the file first so it does not clobber a token Claude Code already rotated. Sends HTTP via system `curl.exe`.
- **macOS auth (`CredentialReader.swift`):** Strictly **read-only**. Reads login Keychain item `Claude Code-credentials` (or `Claude Code-credentials-<8-hex-sha256>` when `CLAUDE_CONFIG_DIR` is set) via `/usr/bin/security`, falling back to `.credentials.json`. Never refreshes tokens, avoiding refresh-token rotation races with Claude Code.
- **Linux auth (`linux/src/data/fetch.rs`):** Strictly **read-only** like macOS. Reads `~/.claude/.credentials.json` (respecting `CLAUDE_CONFIG_DIR`) and never modifies or rotates refresh tokens. Sends HTTP via system `curl` (`-q --proto =https,http`, no `-L`, secrets on stdin only) and kills in-flight `curl` PIDs on Quit. If `curl` is missing (Ubuntu Desktop doesn't ship it, and only the `.deb` depends on it), the card, `--install` and `--diagnose` say so instead of "Offline".
- **Polling & recovery:** Default 120 s interval (minimum 30 s). Manual/early refreshes are throttled to ≥20 s and ignored while rate-limited. Backoff: `429` waits 120 → 240 → 480 → 900 s; offline retries at 10 → 20 → 40 → 80 s. A rejected sign-in is held until Claude Code replaces it, the user explicitly refreshes, or 30 min passes.

### History, forecast & freshness
- **`history.jsonl`:** Append-only samples kept for 35 days. Window identity uses `reset_key = round(resets_at / 600)` because `resets_at` jitters by fractions of a second across polls.
- **Pace forecast:** Ordinary least-squares slope over the last 30 minutes of samples in the current 5-hour window (needs ≥3 samples spanning ≥240 s). ETAs are measured from the last fetch (`eta - age`), rounded coarsely, and hidden when stale or flat.
- **Freshness & pending:** A single `freshness()` rule drives pill, card, tray, menu bar, and taskbar progress. Data is stale on errors, cached-only state, or age `> 2 * interval + 60s`. A window whose reset passed after the last fetch renders as `—` / `updating` (`pending`) and triggers one refresh per window. Displayed `%` rounds half-up and clamps `<100` to `99`.

### Local Claude Code activity
- Scans `~/.claude/projects/**/*.jsonl` (or `$CLAUDE_CONFIG_DIR/projects`) every 5 s, tailing appended bytes and buffering partial trailing lines. Files untouched for >29 days are skipped; truncated or replaced files are re-read from offset 0.
- Deduplicates streamed lines by `(message.id, requestId)` (or content hash if both are missing). Counts `input + output + cache_creation` tokens (excludes cache reads).
- Computes today's tokens/responses, 7-day total, 10-minute burn rate, 5-minute active sessions, and 4 rolling 7-day × 24-hour heatmap weeks sharing one color scale.

## Runtime architecture

### Windows (`rust/`)
- **Threads:** The main UI thread runs the Win32 message loop and owns all windows (hidden host, pill, card, taskbar proxy, tray icon). Worker threads run `LimitsFetcher` and `LogScanner`, communicating via `Arc<Mutex<_>>` and `PostMessageW`. A watchdog restarts the fetch thread if its heartbeat stalls >150 s.
- **Rendering:** Frameless `WS_POPUP` + `WS_EX_NOREDIRECTIONBITMAP` windows backed by premultiplied-alpha DXGI composition swap chains, Direct2D/DirectWrite drawing, DirectComposition layers, and Windows 11 DWM acrylic (`DWMSBT_TRANSIENTWINDOW`).
- **Idle & redraw cost:** The card redraws only when visible fields change (excluding ticking `eta` and rounding chart `now` to whole pixels). Repeating animations (timeline halo, open slide/fade) run as `IDCompositionAnimation`s in the compositor.

### macOS (`macos/`)
- **UI:** `MenuBarExtra(.window)` renders a monochrome template ring (shifting to amber/red at 75%/90%, or grey + amber dot when stale) and opens the 360 pt SwiftUI details card over native popover material.
- **Services:** `UsageStore` coordinates async polling, wake notifications, and `LogReader` (using an autorelease pool per chunk and decoding only counted fields to keep memory low). Repeating animations use Core Animation rather than `TimelineView` to keep idle CPU under 1%.
- **Alerts:**
  - `UsageCore/Alerts.swift` decides what is due. It follows the rules of `rust/src/alerts.rs`, checked against the same cases in `parity_cases.json`. `Platform/Notifier.swift` posts the alert through `UNUserNotificationCenter`.
  - Permission is asked for only from the **Allow…** button in Settings.
  - Alerts are recorded even while they can't be shown, so allowing notifications never brings up old ones.
  - The notification centre is touched only in the installed `.app`: outside a bundle (`swift run`) the call crashes.
  - A single poll that crosses both thresholds records both but shows one banner, for the higher. The rule is the same in `rust/src/alerts.rs`, `linux/src/alerts.rs` and the parity cases.

### Linux (`linux/`)
- **Top bar & GNOME popover:**
  - On GNOME Shell 45–51, a small extension (`linux/gnome-extension/claudial@aaadnan259.github.io/`) draws the live ring and `%` in the top bar. A left-click opens the card in a `PanelMenu.Button` popover; a right-click opens the quick menu.
  - GNOME 50 replaced the button's `vfunc_event` with a click gesture that opens the menu for any mouse button, so on 50+ the extension turns that gesture off and uses its own. 45–49 still go through `vfunc_event`.
  - The Rust daemon exposes `dev.claudial.Service` over session D-Bus (`shell_service.rs`). It draws the same Cairo `CardView` into a BGRA buffer on tmpfs, which is uploaded straight into `St.ImageContent` (`BGRA_8888_PRE`). While the extension is connected, the duplicate `StatusNotifierItem` icon is hidden.
  - On other desktops (KDE Plasma, XFCE, Sway/Waybar), `tray.rs` (`org.kde.StatusNotifierItem` + `com.canonical.dbusmenu`) and the frameless GTK4 `ApplicationWindow` are used instead.
- **UI:** 360 px Cairo + PangoCairo details card shared identically across the GNOME popover, GTK4 fallback window, and headless `--snapshot` PNGs. Redraws only on visible change (60 fps tick active only during open/sweep animations or 90%+ pulse). Closes on `Esc` or click-outside; supports `Ctrl+R` refresh and right-click menu.
- **System integration:** Auto Dark/Light theme via `org.freedesktop.portal.Settings` (`color-scheme` + live `SettingChanged` signal), instant wake recovery via `org.freedesktop.login1.Manager` `PrepareForSleep` (plus 5 s wall-clock polling steps), desktop alerts via `org.freedesktop.Notifications` (with `notify-send` fallback), single-instance Unix socket in `$XDG_RUNTIME_DIR/claudial.sock`, and XDG autostart (`~/.config/autostart/claudial.desktop`).

## Data files & configuration

Data lives in `%APPDATA%\Claudial\` (Windows), `~/Library/Application Support/Claudial/` (macOS), or `${XDG_CONFIG_HOME:-~/.config}/Claudial/` (Linux): `config.json`, `state.json`, `history.jsonl`, and rotating `widget.log` (512 KB). On first start, if `config.json` is absent and the legacy `ClaudeUsageWidget` folder exists, `config.json`, `state.json`, and `history.jsonl` are copied over once (never overwritten).

| `config.json` key | Default | Platforms | Purpose |
|---|---|:---:|---|
| `limits_refresh_seconds` | `120` | Win, Mac, Linux | Usage poll interval (min 30 s) |
| `logs_refresh_seconds` | `5` | Win, Mac, Linux | Local transcript scan interval |
| `alert_thresholds` | `[75, 90]` | Win, Mac, Linux | Toast percentages (`[]` disables) |
| `alert_on_reset` | `true` | Win, Mac, Linux | Toast on timely limit reset (within 30 m) |
| `alert_on_forecast` | `true` | Win, Mac, Linux | Toast when ETA to 100% is under 30 m |
| `theme` | `"auto"` | Win, Mac, Linux | `auto`, `dark`, or `light` |
| `icon_theme` | `"dark"` | Win, Mac, Linux | `dark` (Dark Glass) or `light` (Warm Ceramic) |
| `show_model_limits` | `false` | Win, Mac, Linux | Include per-model `seven_day_*` rows |
| `pill_style` | `"bars"` | Win | `bars`, `ring`, or `text` |
| `dim_when_idle` | `true` | Win | Fade pill when cursor is away |
| `show_only_when_using` | `true` | Win | Auto-hide pill 5 m after Claude activity stops |
| `hide_in_fullscreen` | `true` | Win | Hide pill during fullscreen apps on its monitor |
| `taskbar_button` | `true` | Win | Show taskbar proxy button with progress overlay |
| `margin_px` | `8` | Win | Default edge gap from monitor work area |
| `menu_bar_shows_weekly` | `false` | Mac, Linux | Show weekly `%` next to session `%` in top bar |

Unknown keys or wrong-type values fall back to defaults. `--demo` and unit tests run purely in memory and never write to disk. `state.json` stores pill position, card view (`rings`/`bars`), autostart init flag, alert deduplication keys (insertion-ordered via `serde_json` `preserve_order`), and last-seen windows.

## Platform quirks & invariants

- **Upgrade continuity (Windows & macOS):** User-facing names are `Claudial`, but internal identifiers intentionally remain `ClaudeUsageWidget` (Win32 host class `ClaudeUsageWidgetHost`, single-instance mutex, `AppUserModelID`, `Run` registry value, macOS bundle ID, SwiftPM product, and `CUW_*` env vars) so updates replace the running instance and login entry cleanly without duplicating pinned shortcuts.
- **WARP software rendering (Windows):** D3D11 uses `D3D_DRIVER_TYPE_WARP` instead of a hardware GPU device to save ~60 MB of driver memory (`CUW_GPU=hw` overrides for comparison).
- **Clean exit (Windows):** After the message loop ends, Windows kills any in-flight `curl.exe` handles (`IN_FLIGHT`) and calls `TerminateProcess`: letting Direct2D/DirectComposition destructors run at thread exit can hang. Do not replace this with a kill-on-close Job Object, because `--install` relaunches the installed exe and the card opens URLs in the user's browser.
- **Install, update & uninstall (Windows):**
  - A first install adds the Desktop shortcut and turns on autostart; an update keeps the user's choice for both.
  - It counts as an update if there's an installed-apps entry or a shortcut, or if both the program and the `Run` value exist (versions up to 1.3.0 had no entry).
  - Installs wait for the running process to end and swap the new exe in by rename, so a failure leaves the old one working.
  - Windows can't delete a running exe, so an uninstall started from the installed copy moves it to `%LOCALAPPDATA%\Temp\Claudial-uninstalled-<pid>.exe`; the next install or uninstall deletes it.
  - `--quiet` replaces the message box with the exit code (0 or 1) and `widget.log`.
- **Monitor DPI & focus (Windows):** `W::dpi_scale` reads `GetDpiForMonitor` instead of `GetDpiForWindow` (which lags behind display-scale changes). The pill must stay activatable (not `WS_EX_NOACTIVATE`) so Windows foreground lock allows the card to take focus for `Esc` and deactivate-to-close.
- **Taskbar proxy & icon cache (Windows):** The taskbar button is an unowned hidden window (a minimized owner hides its owned popups). Explorer caches `.lnk` icons by path, so the installer writes content-hashed `app-<theme>-<hash>.ico` files and cleans up older ones when `icon_theme` changes.
- **MSIX sandbox caveat (Windows):** Commands run inside a packaged app (such as the MSIX Claude Desktop app) see a virtualized HKCU and `%APPDATA%`. Run `--install` from a normal terminal.
- **Network & token safety (both):** `CUW_USAGE_URL` and `CUW_TOKEN_URL` only accept loopback hosts (`127.0.0.1`, `localhost`, `[::1]`, no userinfo). Windows calls `curl.exe` with `-q` first (ignore `.curlrc`), `--proto =https,http`, no `-L`, and secrets only on stdin. macOS refuses HTTP redirects via `URLSessionTaskDelegate`.
- **Sleep & DST safety (both):** Polling waits in 5 s wall-clock steps (OS timers pause during sleep); gaps >30 s trigger wake recovery and reset the watchdog heartbeat. Heatmap boundaries use DST-safe `day_start()` instead of assuming local midnight exists.
- **Keychain & login items (macOS):** `/usr/bin/security` avoids repeated Keychain prompts across ad-hoc signed updates; metadata timestamps are checked before reading secrets so denied or unchanged items aren't re-prompted. `SMAppService.mainApp` refuses translocated bundles. `Esc` closes the popover via a local event monitor that clicks the status item so its toggle state stays in sync.
- **Wayland focus & tray (Linux):**
  - `StatusNotifierItem.ProvideXdgActivationToken` is forwarded to GTK4's `set_startup_id` before the card window is presented.
  - Losing focus hides the card, except in the first 350 ms after it opens, so the compositor's focus handoff doesn't close it too early.
  - The card also stays while the tray icon's own menu is open (dbusmenu `opened`/`closed` events), because KDE dismisses open menus when a window closes.
  - `IconPixmap` needs straight alpha, not Cairo's premultiplied pixels, or KDE draws the ring's track almost invisible.
  - When `CUW_DATA_DIR` is set, the single-instance Unix socket lives inside that directory, so isolated tests never collide with a running user instance.

## Testing & diagnostics

- **Unit & parity tests:** `cd rust && cargo test`, `cd macos && swift test`, and `cd linux && cargo test` all verify `shared/fixtures/parity_cases.json` plus platform-specific scanner robustness, config, and endpoint tests.
- **Demo mode (`--demo`):** Uses synthetic usage data and never writes `config.json` or `state.json`. Supported overrides: `CUW_DEMO_OFFLINE=1`, `CUW_DEMO_STILL=1`, `CUW_DEMO_SCENARIO=warn|crit|pending|setup|signin|expired` (plus `denied` on macOS and `CUW_DEMO_NO_CHIP=1` on macOS & Linux).
- **Local mocks & diagnostics:** `CUW_DATA_DIR`, `CUW_CREDS_PATH`, `CUW_PROJECTS_DIR`, `CUW_USAGE_URL`, and `CUW_TOKEN_URL` isolate end-to-end tests (`rust/scripts/*_test.py`, `linux/scripts/mock_network_test.py`) against a loopback mock server. `rust/scripts/install_test.py` tests the installer in a temporary folder (`CUW_INSTALL_TEST`); with `--real`, on GitHub Actions only, it installs, updates and uninstalls for the actual user. macOS and Linux also support `--diagnose` (single live check without UI), `--snapshot <dir>` (headless on Linux), and `--window`.
- **CI & releases:** `.github/workflows/windows.yml`, `macos.yml`, and `linux.yml` run tests and build artifacts on every PR; pushing a `vX.Y.Z` tag (matching `rust/Cargo.toml` and `linux/Cargo.toml`) uploads the Windows `.exe`, universal macOS `.dmg`, Linux `.tar.gz` & `.deb`, and `.sha256` checksums to a draft GitHub Release.
