use std::{
    io::{self, Write},
    time::SystemTime,
};
use std::{os::windows::process::CommandExt, process::Command};
use winreg::{enums::*, RegKey};
fn scheduler() -> Command {
    let mut cmd = Command::new(
        std::path::PathBuf::from(std::env::var_os("SystemRoot").expect("SystemRoot"))
            .join("System32/schtasks.exe"),
    );
    cmd.creation_flags(0x08000000);
    cmd
}
fn task() -> io::Result<Option<(String, bool)>> {
    let name = format!(
        "RustMote-Login-{}",
        std::env::var("USERNAME").unwrap_or_default()
    );
    let out = scheduler()
        .args(["/query", "/tn", &name, "/xml"])
        .output()?;
    if !out.status.success() {
        return Ok(None);
    }
    let xml = String::from_utf8_lossy(&out.stdout);
    let exe = std::env::current_exe()?;
    if !xml.contains(&format!("<Command>{}</Command>", exe.display()))
        || !(xml.contains("<Arguments>--tray</Arguments>")
            || xml.contains("<Arguments>--background</Arguments>"))
    {
        return Err(io::Error::other("登录任务与当前程序路径不符"));
    }
    Ok(Some((name, !xml.contains("<Enabled>false</Enabled>"))))
}
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = "RustMote";
fn command() -> io::Result<String> {
    let exe = std::env::current_exe()?;
    Ok(format!(
        r#""{}" --background"#,
        exe.to_str()
            .ok_or_else(|| io::Error::other("路径编码错误"))?
    ))
}
pub fn enabled() -> io::Result<bool> {
    if let Some((_, on)) = task()? {
        return Ok(on);
    }
    match RegKey::predef(HKEY_CURRENT_USER)
        .open_subkey(RUN)
        .and_then(|k| k.get_value::<String, _>(NAME))
    {
        Ok(value) => {
            let cmd = command()?;
            Ok(value.eq_ignore_ascii_case(&cmd)
                || value.eq_ignore_ascii_case(&cmd.replace(" --background", " --tray")))
        }
        Err(e) if e.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e),
    }
}
pub fn set(on: bool) -> io::Result<bool> {
    if let Some((name, _)) = task()? {
        let out = scheduler()
            .args([
                "/change",
                "/tn",
                &name,
                if on { "/enable" } else { "/disable" },
            ])
            .output()?;
        if !out.status.success() || enabled()? != on {
            return Err(io::Error::other("无法更新登录任务"));
        }
        return Ok(on);
    }
    let (key, _) = RegKey::predef(HKEY_CURRENT_USER).create_subkey(RUN)?;
    if on {
        key.set_value(NAME, &command()?)?
    } else if enabled()? {
        key.delete_value(NAME)?
    }
    enabled()
}
pub fn log(event: &str) {
    let path = crate::config::path().with_file_name("startup.log");
    let _ = std::fs::create_dir_all(path.parent().unwrap());
    let reset = path.metadata().is_ok_and(|m| m.len() > 65536);
    if let Ok(mut f) = std::fs::OpenOptions::new()
        .create(true)
        .write(true)
        .truncate(reset)
        .append(!reset)
        .open(path)
    {
        let t = SystemTime::now()
            .duration_since(SystemTime::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        let _ = writeln!(f, "{t} pid={} {event}", std::process::id());
    }
}
/// Use Windows' per-user Programs known folder (including redirected folders).
pub fn shortcut() -> io::Result<()> {
    let exe = std::env::current_exe()?;
    let path = std::path::PathBuf::from(
        std::env::var_os("SystemRoot").ok_or_else(|| io::Error::other("无法读取 Windows 目录"))?,
    )
    .join("System32/WindowsPowerShell/v1.0/powershell.exe");
    let status=Command::new(path).env("RUSTMOTE_TARGET",&exe).args(["-NoProfile","-NonInteractive","-Command",r#"$ErrorActionPreference='Stop';$dir=[Environment]::GetFolderPath('Programs');$p=Join-Path $dir 'RustMote.lnk';$w=New-Object -ComObject WScript.Shell;$s=$w.CreateShortcut($p);$s.TargetPath=$env:RUSTMOTE_TARGET;$s.Arguments='--settings';$s.WorkingDirectory=Split-Path -Parent $env:RUSTMOTE_TARGET;$s.Description='RustMote';$s.Save();if($w.CreateShortcut($p).TargetPath -ne $env:RUSTMOTE_TARGET){exit 1}"#]).creation_flags(0x08000000).status()?;
    if status.success() {
        Ok(())
    } else {
        Err(io::Error::other("无法创建开始菜单快捷方式"))
    }
}
