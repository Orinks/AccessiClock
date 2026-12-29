# AccessiClock

AccessiClock is a keyboard-first Rust desktop clock. It uses wxDragon for native controls, Chrono for local time, Rodio/CPAL for audio and Prismer/SAPI for Windows speech. This branch is a port under review. Windows and assistive technology testing is still needed.

## Run

For a Windows package, extract the entire folder and open **AccessiClock.exe**. Keep the adjacent **clocks** folder. For portable data, launch `AccessiClock.exe --portable` from a writable folder. A package requires no Python, pip or Cargo.

The clock opens on **Speak time**. Press Space there, Alt+T from the clock tab, or use the configured Windows global shortcut. Use Tab and Shift+Tab for controls and Ctrl+Tab or the tab strip to move between pages. Arrow keys move the calendar selection. Choose **Speak selected date** to read it. F5 plays the saved pack preview, falling back to the hour sound. Ctrl+, opens alarm and quiet hours. Ctrl+D moves to output selection.

Use **Apply settings** or Ctrl+S to save. **Cancel changes** restores saved settings. Test alarm and pack preview use your unsaved selections. Stop audio cancels current playback. Exit always quits. Alt+F4 hides the window when tray mode is enabled and the tray is available. Otherwise it quits. Windows users can enable minimize to tray, sign-in startup and a global shortcut such as Ctrl+Alt+T. Use the notification icon to restore the clock, test a chime, open settings, announce time or exit.

- **Alarm and quiet hours** uses 24-hour HH:MM. Quiet hours include the start and exclude the end. Equal times leave the clock audible. Manual commands and the daily alarm bypass quiet hours. The clock must be running and awake. Deduplication lasts for this process.
- **Chimes** schedules the hour, half and quarters. Grandfather quarters count position. Hour counts are independent. The minute tick plays before the chime. Continuous ticking is opt-in.
- **Audio** selects output and separate chime, voice, alarm and continuous tick volumes. The alarm level covers its sound and spoken message. If a saved output cannot open, playback tries the system default and reports the fallback. Refresh devices on the Packs tab after reconnecting hardware.
- **Speech** chooses 12/24-hour time, style, scheduled reading interval, speech rate, Windows voice and focus announcements. Readings use wall-clock boundaries. Natural phrasing applies to 12-hour system speech.
- **Packs** selects a native sound pack and an independent recorded time voice. See the [manifest and Steve’s Clock compatibility notes](docs/packs.md).
- **General** imports settings for review, exports a JSON copy and controls startup. Imported settings leave sign-in startup unchanged and disable the imported global shortcut until explicitly enabled.

The normal data folder is `%APPDATA%\AccessiClock` or `$XDG_CONFIG_HOME/AccessiClock` (default `~/.config/AccessiClock`). Portable mode uses `data` beside the executable. On first run the program reads an existing wxPython `config.json` if present. Apply creates `rust-config.json` atomically. Migration accepts a UTF-8 BOM, normalizes short times, clamps legacy volume and speech rate and carries positive legacy volume to the alarm. A legacy chime volume of zero keeps the alarm at its 85% default. Setting the Rust alarm volume to zero explicitly mutes it. Invalid files produce a status message and defaults. Back up a malformed file before applying. Optional error logging writes `accessiclock.log` alongside settings.

## Build from source

Use stable Rust (edition 2024, recent stable recommended), CMake, a C++ compiler, libclang and network access for the first wxWidgets source build. Run from the repository root.

On Windows use the x64 MSVC toolchain, Visual Studio C++ desktop workload, Windows SDK and LLVM on PATH. Set LIBCLANG_PATH to the directory containing libclang.dll if necessary.

```powershell
.\start.ps1
cargo test --locked
.\scripts\package.ps1
```

The packaging script builds release mode, stages the executable and clocks, checks the staged window and creates `dist/AccessiClock-Windows.zip`. The build workflow tests this path without publishing. The previous tag-driven Python release workflow is retired on this branch.

On Debian/Ubuntu install `build-essential cmake libclang-dev pkg-config libgtk-3-dev libgl-dev libglu1-mesa-dev libjpeg-dev libtiff-dev libasound2-dev libssl-dev espeak-ng xvfb xauth`. On macOS install Xcode command line tools and CMake. Unix builds use espeak-ng or macOS say for system speech. Tray, global shortcut, system voice picker and login registration are Windows-only. macOS is unverified.

```sh
./start.sh
cargo test --locked
cargo clippy --locked --all-targets -- -D warnings
xvfb-run -a ./start.sh --portable --smoke-test
```

On a desktop omit xvfb-run. For a Unix release build run `cargo build --release --locked` and copy `src/accessiclock/clocks` beside the binary. The native smoke test opens the real window, checks startup focus, labels, the clock display, settings and bundled pack discovery, then exits. It does not verify spoken output. Test Windows manually with NVDA and Narrator, especially tab order, quiet hours, tray restoration, hotkey conflicts and device changes.

The [legacy Python README](docs/python-reference.md) and source remain available for migration comparisons. The Rust executable uses only the clock assets from the old tree.
