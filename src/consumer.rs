//! Windows consumer-control reports only. Never register the keyboard usage page.
use crate::radio::Packet;
use std::{
    mem::size_of,
    ptr::null_mut,
    sync::mpsc::{sync_channel, SyncSender},
    thread,
};
use windows_sys::Win32::{
    System::Threading::GetCurrentThreadId,
    UI::{Input::*, WindowsAndMessaging::*},
};
pub struct Consumer(u32, Option<thread::JoinHandle<()>>);
impl Consumer {
    pub fn open(addr: u64, tx: SyncSender<Packet>) -> Option<Self> {
        let (ready, rx) = sync_channel(1);
        let ident = format!("{addr:012X}");
        let worker = thread::spawn(move || unsafe {
            // A message-only window on a private thread lets us handle only its WM_INPUT messages.
            let h = CreateWindowExW(
                0,
                windows_sys::w!("STATIC"),
                std::ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                null_mut(),
                null_mut(),
                std::ptr::null(),
            );
            if h.is_null() {
                return;
            }
            let mut reg = RAWINPUTDEVICE {
                usUsagePage: 12,
                usUsage: 1,
                dwFlags: RIDEV_INPUTSINK,
                hwndTarget: h,
            };
            if RegisterRawInputDevices(&reg, 1, size_of::<RAWINPUTDEVICE>() as u32) == 0 {
                DestroyWindow(h);
                return;
            }
            if ready.send(GetCurrentThreadId()).is_ok() {
                let mut m = MSG::default();
                while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
                    if m.message == WM_INPUT && m.hwnd == h {
                        read(m.lParam, &ident, &tx);
                    }
                    DispatchMessageW(&m);
                }
            }
            reg.dwFlags = RIDEV_REMOVE;
            reg.hwndTarget = null_mut();
            RegisterRawInputDevices(&reg, 1, size_of::<RAWINPUTDEVICE>() as u32);
            DestroyWindow(h);
        });
        let tid = rx.recv().ok()?;
        Some(Self(tid, Some(worker)))
    }
}
impl Drop for Consumer {
    fn drop(&mut self) {
        if unsafe { PostThreadMessageW(self.0, WM_QUIT, 0, 0) } != 0 {
            if let Some(t) = self.1.take() {
                let _ = t.join();
            }
        }
    }
}
unsafe fn read(handle: isize, ident: &str, tx: &SyncSender<Packet>) {
    let mut raw = [0u64; 128];
    let mut len = std::mem::size_of_val(&raw) as u32;
    let start = size_of::<RAWINPUTHEADER>();
    let n = GetRawInputData(
        handle as _,
        RID_INPUT,
        raw.as_mut_ptr().cast(),
        &mut len,
        start as u32,
    ) as usize;
    if n < start + 8 || n > std::mem::size_of_val(&raw) {
        return;
    }
    let header = raw.as_ptr().cast::<RAWINPUTHEADER>().read_unaligned();
    if header.dwType != RIM_TYPEHID || header.hDevice.is_null() {
        return;
    }
    let mut name = [0u16; 512];
    let mut size = name.len() as u32;
    let count = GetRawInputDeviceInfoW(
        header.hDevice,
        RIDI_DEVICENAME,
        name.as_mut_ptr().cast(),
        &mut size,
    ) as usize;
    if count == 0 || count > name.len() {
        return;
    }
    let path = String::from_utf16_lossy(&name[..count]).to_ascii_uppercase();
    if !path.contains(ident) || !path.contains("18D1") || !path.contains("9450") {
        return;
    }
    // The two DWORDs preceding bRawData are report length and report count.
    let data = std::slice::from_raw_parts(raw.as_ptr().cast::<u8>(), n);
    let data = &data[start..];
    let width = u32::from_le_bytes(data[..4].try_into().unwrap()) as usize;
    let total = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    if !(3..=128).contains(&width) {
        return;
    }
    for b in data[8..].chunks_exact(width).take(total) {
        if b[0] == 2 {
            let _ = tx.try_send(Packet::RawKey(crate::radio::consumer_usage(&b[1..])));
        }
    }
}
