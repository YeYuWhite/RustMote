# RustMote

[简体中文使用说明](README.zh-CN.md)

Windows x64 desktop bridge for the Google Chromecast Remote. Native Rust, WinRT BLE, ATVV 1.0, IMA ADPCM, WASAPI via CPAL, egui and a notification-area icon. Chinese UI. Independent project, not affiliated with Google.

## Try it

1. Pair the remote in Windows. Install [VB-CABLE](https://vb-audio.com/Cable/) separately. Set CABLE Input to stereo 48 kHz. Pick CABLE Output as the recording device in your dictation app.
2. Exit any existing remote client completely. Run RustMote.exe as a regular user. Select your paired remote, connect and match the shortcut to your IME. Default: hold Ctrl + Left Windows. Hold the remote mic button to talk and release to finish.
3. Close or minimize to the tray. Double-click to restore, right-click to quit. --tray starts hidden. Enable automatic connection in the audio panel separately.

The app does not transcribe speech itself. Test with your physical keyboard first. Higher-integrity applications can reject simulated input. The appearance panel follows the Windows theme or forces light/dark mode and offers seven accent colors. Map vertical/horizontal wheel actions or shortcuts in the buttons panel. A green label means the button has been received during this run, not that it has a binding. Netflix and YouTube are independent. The optional Browser Home reservation affects the browser-home key on all keyboards while connected and mapped. It does not remap the ordinary Home key. Other original actions may still occur. Only the public-address Chromecast 18D1:9450 ATVV 1.0 128-byte format has been targeted.

Settings (including the paired address) live in %LOCALAPPDATA%/RustMote and should not be shared. No audio or recognized text is saved by RustMote. --diagnostics writes the latest connection and key status locally. A local check for the previous client uses 127.0.0.1:8787. No remote speech service is bundled; your IME has its own policy.

## Build on Windows

Use a current stable x86_64 Windows Rust toolchain. Tested locally with the GNU toolchain and MinGW. No Python, Frida or WSL runtime required.

    cargo build --locked --release
    cargo test --locked --release
    cargo clippy --locked --release --all-targets -- -D warnings
    cargo fmt --check
    rustfmt --edition 2021 --check src/view.rs
    ./package.ps1

The unsigned portable archive is written to dist. Hardware validation requires a real paired remote and the audio driver. To roll back, quit via the tray, disable this client's startup entry, then start the previous app.

Based on the protocol and audio handling of [VibeMote](https://github.com/Tilkmilk/vibe-mote). Original MIT notice included in LICENSE.
