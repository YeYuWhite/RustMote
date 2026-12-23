#![windows_subsystem = "windows"]
mod audio;
mod config;
mod consumer;
mod endpoints;
mod engine;
mod hotkey;
mod radio;
mod startup;
mod ui;
use eframe::egui;
use windows_sys::Win32::{
    Foundation::{GetLastError, ERROR_ALREADY_EXISTS},
    System::Threading::CreateMutexW,
    UI::WindowsAndMessaging::*,
};
fn main() {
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
        return;
    }
    unsafe {
        let h = CreateMutexW(
            std::ptr::null(),
            0,
            windows_sys::w!("Local\\RustMoteDesktopV1"),
        );
        if h.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            if !std::env::args().any(|a| a == "--tray") {
                ui::restore();
            }
            return;
        }
    }
    startup::log(if std::env::args().any(|a| a == "--tray") {
        "tray launch"
    } else {
        "interactive launch"
    });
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
}
