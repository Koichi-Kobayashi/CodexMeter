# Codex Meter

**English** · [日本語](README.ja.md)

Codex Meter is a desktop widget for Windows 11 x64. It reads your local Codex session logs to show how much of your 5-hour and weekly allowances remains, when they reset, and how many tokens you use. It also tracks cache hit rates. The app runs locally without calling external APIs or reading authentication files.

![Full view with allowance rings and a seven-day token usage chart](docs/images/english.png)

![Compact view with horizontal bars and reset countdowns](docs/images/compacten.png)

Both screenshots use synthetic session logs.

## Getting started

Place `CodexMeter.exe` in a local folder and run it. On first launch, the widget appears while Codex Meter imports your history in the background. Launching it again brings the existing window into view.

| Action | What it does |
|---|---|
| Drag an empty area in the header | Moves the widget. Release near the edge of the desktop work area to snap it into place. |
| Click the diagonal arrows in the upper right | Switches between full and compact views. Each view remembers its own position. |
| Click the gear | Opens settings for language, theme, window behavior, notifications, and the log location. Click **Save** to apply changes. |
| Click the pin in compact view | Toggles **Always on top**. |
| Click a ring, chart, card, or compact data row | Opens the usage details window. |
| Hover over a chart | Shows the value at the pointer. |
| Click the refresh icon in the lower right | Checks for new files and log entries. |
| Left-click the system tray icon | Shows or hides the widget. |
| Right-click the system tray icon | Opens the menu, where you can turn off click-through, reset the window position, or quit. |

In **Settings → Widget numbers**, choose comma-separated counts (`1,234,567`) or abbreviations (`1.23M`). New installations use commas. Updates keep your saved preference. The details window and chart tooltips always show full counts with commas.

By default, closing the widget leaves Codex Meter running in the system tray. Choose **Quit** from the tray menu to exit completely.

**Start at login** is off by default. When you enable it, Codex Meter registers the current executable path in the Windows Run registry key for your user account. Turn it off before moving or deleting the executable.

## Building from source

1. On Windows 11 x64, install Visual Studio Build Tools with the **Desktop development with C++** workload. Include the x64 MSVC compiler and the Windows SDK with `rc.exe`.
2. Install [rustup](https://rustup.rs/) and open a new PowerShell window. The project uses Rust 1.100.1 and Edition 2024. The first build needs an internet connection to download the toolchain and dependencies.
3. Open the repository folder containing `Cargo.toml` and run these commands.

```powershell
rustup toolchain install 1.100.1-x86_64-pc-windows-msvc --profile minimal --component rustfmt --component clippy
cargo build --release --locked
.\target\release\codex-meter.exe
```

Cargo writes the executable to `target\release\codex-meter.exe` by default. If you set `CARGO_TARGET_DIR`, look in its `release` subfolder. The executable includes the Slint UI, the app icon, and SQLite.

For development, quit any running instance from the system tray, then use `cargo run`.

### Quality checks

```powershell
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo build --release
```

Tests use synthetic data in temporary directories. Keep `Cargo.lock` under version control.

## Logs and local storage

- **Codex home** should point to the folder containing `sessions`. If you leave it blank, Codex Meter checks `CODEX_HOME` and falls back to `%USERPROFILE%\.codex`.
- **Settings and index** are stored in `%LOCALAPPDATA%\CodexMeter` as `settings.toml` and `meter-*.sqlite`. Set `CODEX_METER_DATA` to use a separate data folder. Keep the database private because it contains project paths and session IDs.
- **Rebuilding the index** requires quitting the app from the system tray. Move the relevant SQLite file and its `-wal` and `-shm` files to a backup folder, then restart the app. Leave the original logs in place. The rebuild cannot recover records from deleted logs or the history of notifications already sent.

## Reading the dashboard

- **Language and dates.** Codex Meter starts in Japanese if the Windows display language is Japanese. Otherwise, it starts in English. Times and reporting periods use your local time zone. Enter custom dates as `YYYY-MM-DD`. Both dates are included.
- **Account scope.** Codex Meter groups records by the creator information in the logs and displays the group associated with the latest event. It does not check which account is signed in. If the creator is unknown, it shows only the latest thread. A separate breakdown of ChatGPT usage is unavailable from these logs.
- **Allowances.** The 5-hour and weekly indicators show the percentage remaining. **LIVE** means both readings are current. If a reading is more than 15 minutes old or its reset time has passed, the widget shows **Waiting** until a new reading arrives. Codex Meter never assumes an allowance has refilled or estimates it from token counts.

## Further reading

The following technical notes are in Japanese.

[Log format](docs/log-format.md) · [Architecture and limitations](docs/architecture.md) · [Performance measurements](docs/performance.md)

## License

Codex Meter source code is available under the [MIT License](LICENSE).
