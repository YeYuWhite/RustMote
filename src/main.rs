#![windows_subsystem = "windows"]
mod audio;
mod config;
mod consumer;
mod endpoints;
mod engine;
mod hotkey;
mod ipc;
mod radio;
mod sayhand_priority;
mod startup;
mod ui;
use eframe::egui;
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::*,
};
fn main() {
    if let Err(err) = run() {
        crate::startup::log("launch failed");
        if !std::env::args().any(|a| {
            matches!(
                a.as_str(),
                "--background" | "--tray" | "--status" | "--quit"
            )
        }) {
            let message: Vec<u16> = err.to_string().encode_utf16().chain([0]).collect();
            unsafe {
                MessageBoxW(
                    std::ptr::null_mut(),
                    message.as_ptr(),
                    windows_sys::w!("RustMote"),
                    MB_ICONERROR,
                );
            }
        }
        eprintln!("{err}");
        std::process::exit(1)
    }
}
fn run() -> std::io::Result<()> {
    let has = |s: &str| std::env::args().any(|a| a == s);
    if has("--add-shortcut") {
        return Err(std::io::Error::other("独立预览版不修改原版开始菜单"));
    }
    // Read-only routing diagnostic: deliberately before any IPC, audio or BLE.
    if has("--route-check") {
        let c = config::Config::read();
        let route =
            sayhand_priority::choose(c.audio_only, c.sayhand_priority, &c.shortcut, c.tap, || {
                sayhand_priority::trusted(&c.sayhand_path)
            });
        let selected = if route.key.is_none() {
            "audio-only"
        } else if route.priority {
            "sayhand-f24"
        } else {
            "original"
        };
        println!(
            "route={} priority_enabled={} hold={}",
            selected, c.sayhand_priority, !route.tap
        );
        return Ok(());
    }
    if has("--status") || has("--quit") {
        let quit = has("--quit");
        let s = ipc::request(if quit { b'Q' } else { b'S' })?;
        println!(
            "connected={} running={} talking={} frames={} {}",
            s.connected, s.running, s.talking, s.frames, s.note
        );
        return Ok(());
    }
    if has("--background") || has("--tray") || has("--diagnostics") {
        return ipc::background();
    }
    if std::env::args().any(|a| a == "--check") {
        let _apt = radio::Apartment::init().unwrap();
        let peers = radio::discover().unwrap();
        let cable = audio::Sink::open("");
        let msg = format!(
            "paired={} remote={} cable={} elevated={:?}",
            peers.len(),
            peers.iter().any(|p| p.0.to_lowercase().contains("remote")),
            cable.as_ref().map(|_| "ok").unwrap_or_else(|e| e.as_str()),
            hotkey::elevated(std::process::id())
        );
        println!("{msg}");
        return Ok(());
    }
    unsafe {
        let h = CreateMutexW(
            std::ptr::null(),
            0,
            windows_sys::w!("Local\\RustMoteSettingsV5"),
        );
        if h.is_null() {
            return Err(std::io::Error::last_os_error());
        }
        if GetLastError() == ERROR_ALREADY_EXISTS {
            ui::restore();
            return Ok(());
        }
    }
    ipc::ensure()?;
    let opts = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_inner_size([910., 696.])
            .with_min_inner_size([800., 590.])
            .with_icon(egui::IconData {
                rgba: ui::icon(),
                width: 64,
                height: 64,
            }),
        ..Default::default()
    };
    if let Err(e) = eframe::run_native(
        "RustMote",
        opts,
        Box::new(|cc| Ok(Box::new(ui::App::new(&cc.egui_ctx)))),
    ) {
        let s: Vec<u16> = format!("启动失败：{e}").encode_utf16().chain([0]).collect();
        unsafe {
            startup::log("window initialization failed");
            MessageBoxW(
                std::ptr::null_mut(),
                s.as_ptr(),
                windows_sys::w!("RustMote"),
                MB_ICONERROR,
            );
        }
    }
    Ok(())
}
