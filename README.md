# RustMote

**[简体中文 · 从零安装、蓝牙配对、微信输入法与按键设置](README.zh-CN.md)**

Use a Google Chromecast Voice Remote as a push-to-talk microphone and shortcut controller on Windows x64. RustMote sends audio to VB-CABLE and triggers your dictation app. It does not transcribe speech. Native Rust, Chinese UI, no Python or Frida runtime. Independent project, not affiliated with Google.

## Quick start

1. Download **RustMote-windows-x64.zip** from the release assets when available, or [build it](#build). Extract it to a permanent folder. The portable app is unsigned. Exit any previous remote client first.
2. In Windows Bluetooth settings choose Add device. Hold **Back + Home** on the remote until the LED flashes, then pair Chromecast Remote. Target: Google 18D1:9450, public-address BLE, ATVV 1.0, 128-byte audio packets. Other models are unverified.
3. Install [VB-CABLE](https://vb-audio.com/Cable/) separately as administrator and reboot. Open `mmsys.cpl`. Set playback **CABLE Input** to stereo 48 kHz, keeping your usual speakers as default. Select recording **CABLE Output** as your dictation microphone. Allow desktop microphone access.
4. Test the dictation shortcut with a physical keyboard. Start `RustMote.exe` as a regular user. Select the paired remote in 设备与诊断. Set the same hold shortcut in 语音与音频 (default `CTRL + LWIN`), save, and connect from 概览. Focus Notepad, hold the mic button, speak, and release.
5. In 按键映射, choose tap or hold and type a shortcut directly or capture a keyboard, mouse, or vertical wheel action. Save and reconnect. If the OS takes a shortcut first, type it manually. Holding Home mapped to `ALT + TAB` supports left/right selection on remotes that report both keys. A blank mapping sends nothing extra.

Closing minimizes to the tray. Double-click to restore, right-click to quit. Login startup and automatic connection are separate options. `--tray` starts hidden. Disable startup before moving or uninstalling the app. Quit before replacing the executable.

New installs use the desktop preset: hold Up/Down to scroll, Left/Right for arrows, tap OK for Enter and hold Home for Alt+Tab with browser-home interception. Existing configurations are preserved. In 按键映射, 桌面预设 fills only empty slots. Save to apply.

## Limits and privacy

The audio panel defaults to VB-CABLE and lists compatible stereo 48 kHz outputs. Selecting speakers plays speech out loud. The optional 15-second meter reads CABLE Output. Changing the Windows default microphone is manual, affects other apps and uses an undocumented Windows interface. Restore requires a backup created by a previous switch. For an unrecognized Source key, use 识别信号源键 and press only Source within eight seconds. Infrared-only buttons cannot be mapped over Bluetooth.

- Windows may reject simulated input in elevated windows. Original actions may still occur. Optional Home, Back and volume/mute reservations also affect those dedicated keys on other keyboards while connected and mapped. Ordinary Home is unaffected.
- Settings under `%LOCALAPPDATA%\RustMote` include a device address. Do not publish this directory. Startup and connection events go to `startup.log`. Optional `--diagnostics` adds remote button diagnostics and a local `status.log`. No audio or dictated text is saved by RustMote. Your IME has its own privacy policy. A local probe checks 127.0.0.1:8787 for another client.

## Build

On Windows x64 install [Rust stable](https://rustup.rs/) and the linker for your target (Visual Studio Build Tools with Desktop development with C++ for MSVC, or MinGW for GNU). From the repository root in PowerShell:

    rustup component add clippy rustfmt
    cargo fmt --check
    rustfmt --edition 2021 --check src/view.rs
    cargo test --release --locked
    cargo clippy --release --locked --all-targets -- -D warnings
    cargo build --release --locked
    ./package.ps1

Run `target/release/rust-mote.exe` or distribute `dist/RustMote-windows-x64.zip`. The archive includes the program, both guides and the license, not a driver. Hardware tests require a paired remote and the audio driver. The GitHub Actions workflow builds an artifact, not a public release.

Protocol and audio handling based on [VibeMote](https://github.com/Tilkmilk/vibe-mote). Original MIT notice included in [LICENSE](LICENSE).
