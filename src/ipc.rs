//! Single local client at a time. Only the installed executable in the same
//! logon session can request status, reload saved settings, stop or quit.
use crate::{
    config::Config,
    engine::{Cmd, Engine, Status},
};
use std::{
    fs::{File, OpenOptions},
    io::{self, Read, Write},
    os::windows::{
        fs::OpenOptionsExt,
        io::{AsRawHandle, FromRawHandle},
    },
    ptr::null_mut,
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::{
    Foundation::*,
    Security::{Authorization::*, SECURITY_ATTRIBUTES},
    Storage::FileSystem::*,
    System::{Pipes::*, RemoteDesktop::ProcessIdToSessionId, Threading::*},
};
const MAX: usize = 256 * 1024;
fn session(pid: u32) -> io::Result<u32> {
    let mut n = 0;
    if unsafe { ProcessIdToSessionId(pid, &mut n) } == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(n)
}
fn path() -> io::Result<String> {
    Ok(format!(
        r"\\.\pipe\RustMote.Core.v5.{}",
        session(std::process::id())?
    ))
}
fn peer(f: &File, server: bool) -> io::Result<()> {
    unsafe {
        let mut pid = 0;
        let get = if server {
            GetNamedPipeClientProcessId
        } else {
            GetNamedPipeServerProcessId
        };
        if get(f.as_raw_handle(), &mut pid) == 0 || session(pid)? != session(std::process::id())? {
            return Err(io::ErrorKind::PermissionDenied.into());
        }
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return Err(io::Error::last_os_error());
        }
        let mut b = vec![0u16; 32768];
        let mut len = b.len() as u32;
        let ok = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut len);
        CloseHandle(h);
        if ok == 0
            || !String::from_utf16_lossy(&b[..len as usize])
                .eq_ignore_ascii_case(&std::env::current_exe()?.to_string_lossy())
        {
            return Err(io::Error::other("后台与设置程序的路径不同，请先退出旧版本"));
        }
        Ok(())
    }
}
fn pipe() -> io::Result<File> {
    let name: Vec<u16> = path()?.encode_utf16().chain([0]).collect();
    unsafe {
        let mut sd = null_mut();
        // Protected DACL: owner only. Reject network clients even with matching credentials.
        if ConvertStringSecurityDescriptorToSecurityDescriptorW(
            windows_sys::w!("D:P(A;;GA;;;OW)"),
            1,
            &mut sd,
            null_mut(),
        ) == 0
        {
            return Err(io::Error::last_os_error());
        }
        let sa = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: sd,
            bInheritHandle: 0,
        };
        let h = CreateNamedPipeW(
            name.as_ptr(),
            PIPE_ACCESS_DUPLEX | FILE_FLAG_FIRST_PIPE_INSTANCE,
            PIPE_REJECT_REMOTE_CLIENTS,
            1,
            MAX as u32,
            64,
            1000,
            &sa,
        );
        let result = if h == INVALID_HANDLE_VALUE {
            Err(io::Error::last_os_error())
        } else {
            Ok(File::from_raw_handle(h))
        };
        LocalFree(sd);
        result
    }
}
fn receive(f: &mut File, b: &mut [u8]) -> io::Result<()> {
    let start = Instant::now();
    loop {
        let mut n = 0;
        if unsafe {
            PeekNamedPipe(
                f.as_raw_handle(),
                null_mut(),
                0,
                null_mut(),
                &mut n,
                null_mut(),
            )
        } == 0
        {
            return Err(io::Error::last_os_error());
        }
        if n as usize >= b.len() {
            return f.read_exact(b);
        }
        if start.elapsed() > Duration::from_secs(2) {
            return Err(io::ErrorKind::TimedOut.into());
        }
        thread::sleep(Duration::from_millis(2));
    }
}
fn serve(f: &mut File, e: &Engine) -> io::Result<bool> {
    peer(f, true)?;
    let mut op = [0];
    receive(f, &mut op)?;
    match op[0] {
        b'C' => e.send(Cmd::Connect(Box::new(Config::read()))),
        b'D' => e.send(Cmd::Stop),
        b'R' => e.send(Cmd::Scan),
        b'Q' | b'S' => {}
        _ => return Err(io::ErrorKind::InvalidInput.into()),
    }
    let data = serde_json::to_vec(&e.status())?;
    if data.len() + 4 > MAX {
        return Err(io::ErrorKind::InvalidData.into());
    }
    f.write_all(&(data.len() as u32).to_le_bytes())?;
    f.write_all(&data)?;
    let mut ack = [0];
    receive(f, &mut ack)?;
    Ok(op[0] == b'Q' && ack == [1])
}
pub fn background() -> io::Result<()> {
    // Do not open a second BLE client alongside a still running pre-0.5 build.
    let legacy =
        unsafe { CreateMutexW(null_mut(), 0, windows_sys::w!("Local\\RustMoteDesktopV1")) };
    if legacy.is_null() {
        return Err(io::Error::last_os_error());
    }
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        unsafe {
            CloseHandle(legacy);
        }
        for _ in 0..15 {
            if request(b'S').is_ok() {
                return Ok(());
            }
            thread::sleep(Duration::from_millis(30));
        }
        return Err(io::Error::other("已有旧版本或其它目录的后台进程"));
    }
    let mut f = pipe()?;
    crate::startup::log("background ready");
    let e = Engine::new();
    let c = Config::read();
    if c.auto {
        if c.validate().is_ok() {
            crate::startup::log("auto connect requested");
            e.send(Cmd::Connect(Box::new(c)))
        } else {
            crate::startup::log("invalid configuration")
        }
    }
    loop {
        let h = f.as_raw_handle();
        if unsafe { ConnectNamedPipe(h, null_mut()) } == 0
            && unsafe { GetLastError() } != ERROR_PIPE_CONNECTED
        {
            let e = io::Error::last_os_error();
            if e.raw_os_error() == Some(ERROR_NO_DATA as i32) {
                unsafe {
                    DisconnectNamedPipe(h);
                }
                continue;
            }
            return Err(e);
        }
        let quit = serve(&mut f, &e).unwrap_or(false);
        unsafe {
            DisconnectNamedPipe(h);
        }
        if quit {
            break;
        }
    }
    Ok(())
}
pub fn request(op: u8) -> io::Result<Status> {
    let name = path()?;
    let start = Instant::now();
    let mut f = loop {
        match OpenOptions::new()
            .read(true)
            .write(true)
            .custom_flags(SECURITY_SQOS_PRESENT | SECURITY_IDENTIFICATION)
            .open(&name)
        {
            Ok(f) => break f,
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY as i32)
                    && start.elapsed() < Duration::from_millis(600) =>
            {
                thread::sleep(Duration::from_millis(5))
            }
            Err(e) => return Err(e),
        }
    };
    peer(&f, false)?;
    f.write_all(&[op])?;
    let mut size = [0; 4];
    receive(&mut f, &mut size)?;
    let size = u32::from_le_bytes(size) as usize;
    if size == 0 || size > MAX - 4 {
        return Err(io::ErrorKind::InvalidData.into());
    }
    let mut b = vec![0; size];
    receive(&mut f, &mut b)?;
    let status = serde_json::from_slice(&b)?;
    f.write_all(&[1])?;
    Ok(status)
}
pub fn ensure() -> io::Result<()> {
    match request(b'S') {
        Ok(_) => return Ok(()),
        Err(e) if e.kind() == io::ErrorKind::NotFound => {}
        Err(e) => return Err(e),
    }
    let mut child = std::process::Command::new(std::env::current_exe()?)
        .arg("--background")
        .spawn()?;
    for _ in 0..100 {
        thread::sleep(Duration::from_millis(40));
        if request(b'S').is_ok() {
            return Ok(());
        }
        if child.try_wait()?.is_some() {
            break;
        }
    }
    Err(io::Error::other("无法连接后台，请先退出旧版 RustMote"))
}
