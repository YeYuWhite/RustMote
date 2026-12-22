use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Security::*,
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const WHEELS: [(&str, &str); 4] = [
    ("WHEEL_UP", "滚轮向上"),
    ("WHEEL_DOWN", "滚轮向下"),
    ("WHEEL_LEFT", "横滚向左"),
    ("WHEEL_RIGHT", "横滚向右"),
];
pub fn wheel_code(s: &str) -> Option<(u32, i32)> {
    match s.trim().to_ascii_uppercase().as_str() {
        "WHEEL_UP" => Some((MOUSEEVENTF_WHEEL, 120)),
        "WHEEL_DOWN" => Some((MOUSEEVENTF_WHEEL, -120)),
        "WHEEL_LEFT" => Some((MOUSEEVENTF_HWHEEL, -120)),
        "WHEEL_RIGHT" => Some((MOUSEEVENTF_HWHEEL, 120)),
        _ => None,
    }
}
pub fn wheel((flags, d): (u32, i32)) -> bool {
    let input = INPUT {
        r#type: INPUT_MOUSE,
        Anonymous: INPUT_0 {
            mi: MOUSEINPUT {
                dwFlags: flags,
                mouseData: d as u32,
                ..Default::default()
            },
        },
    };
    unsafe { SendInput(1, &input, size_of::<INPUT>() as i32) == 1 }
}
fn code(s: &str) -> Option<u16> {
    Some(match s {
        "LWIN" | "WIN" => 91,
        "RWIN" => 92,
        "CTRL" | "LCTRL" => 162,
        "RCTRL" => 163,
        "ALT" | "LALT" => 164,
        "RALT" => 165,
        "SHIFT" | "LSHIFT" => 160,
        "RSHIFT" => 161,
        "SPACE" => 32,
        "ENTER" => 13,
        "ESC" => 27,
        "TAB" => 9,
        "BACKSPACE" => 8,
        "BACKSLASH" => 220,
        "UP" => 38,
        "DOWN" => 40,
        "LEFT" => 37,
        "RIGHT" => 39,
        "HOME" => 36,
        "END" => 35,
        "PAGEUP" => 33,
        "PAGEDOWN" => 34,
        "DELETE" => 46,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => s.as_bytes()[0] as u16,
        s if s.starts_with('F') => {
            111 + s[1..]
                .parse::<u16>()
                .ok()
                .filter(|v| (1..=24).contains(v))?
        }
        _ => return None,
    })
}
pub fn parse(s: &str) -> Result<Vec<u16>, String> {
    let mut out = vec![];
    for word in s.to_ascii_uppercase().split('+') {
        let k = code(word.trim()).ok_or_else(|| format!("无法识别按键：{}", word.trim()))?;
        if !out.contains(&k) {
            out.push(k)
        }
    }
    if out.len() > 4
        || out[..out.len() - 1]
            .iter()
            .any(|k| !matches!(k, 91 | 92 | 160..=165))
    {
        return Err("最多四个键，主键放在最后".into());
    }
    Ok(out)
}
pub fn elevated(pid: u32) -> Option<bool> {
    unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if h.is_null() {
            return None;
        }
        let mut tok = null_mut();
        let ok = OpenProcessToken(h, TOKEN_QUERY, &mut tok);
        CloseHandle(h);
        if ok == 0 {
            return None;
        }
        let mut e = TOKEN_ELEVATION::default();
        let mut n = 0;
        let ok = GetTokenInformation(
            tok,
            TokenElevation,
            (&mut e as *mut TOKEN_ELEVATION).cast(),
            size_of::<TOKEN_ELEVATION>() as _,
            &mut n,
        );
        CloseHandle(tok);
        (ok != 0).then_some(e.TokenIsElevated != 0)
    }
}
fn foreground() -> u32 {
    unsafe {
        let mut id = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut id);
        id
    }
}
pub fn context() -> String {
    let pid = foreground();
    let tag = unsafe {
        let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        let mut b = [0u16; 512];
        let mut len = b.len() as u32;
        if h.is_null() {
            false
        } else {
            let ok = QueryFullProcessImageNameW(h, 0, b.as_mut_ptr(), &mut len);
            CloseHandle(h);
            ok != 0
                && std::path::Path::new(&String::from_utf16_lossy(&b[..len as usize]))
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("Kettu.exe"))
        }
    };
    format!(
        "{} / {}",
        if tag { "Kettu" } else { "前台" },
        match elevated(pid) {
            Some(true) => "管理员",
            Some(false) => "普通权限",
            None => "权限未知",
        }
    )
}
fn send(v: &[u16], release: bool) -> usize {
    let events: Vec<INPUT> = v
        .iter()
        .map(|&k| {
            let scan = unsafe { MapVirtualKeyW(k as u32, MAPVK_VK_TO_VSC_EX) };
            let mut f = if scan > 255 || matches!(k, 91 | 92 | 163 | 165) {
                KEYEVENTF_EXTENDEDKEY
            } else {
                0
            };
            if release {
                f |= KEYEVENTF_KEYUP;
            }
            INPUT {
                r#type: INPUT_KEYBOARD,
                Anonymous: INPUT_0 {
                    ki: KEYBDINPUT {
                        wVk: k,
                        wScan: (scan & 255) as u16,
                        dwFlags: f,
                        ..Default::default()
                    },
                },
            }
        })
        .collect();
    unsafe { SendInput(events.len() as _, events.as_ptr(), size_of::<INPUT>() as _) as usize }
}
#[derive(Default)]
pub struct Held(Vec<u16>);
impl Held {
    pub fn press(&mut self, s: &str) -> Result<String, String> {
        let v = parse(s)?;
        if !self.0.is_empty() {
            return Err("上一组快捷键尚未释放".into());
        }
        if v.iter()
            .chain([16, 17, 18, 91, 92].iter())
            .any(|&k| unsafe { GetAsyncKeyState(k as i32) } < 0)
        {
            return Err("键盘修饰键已按住，本次只传音频".into());
        }
        let target = foreground();
        let higher = elevated(target) == Some(true) && elevated(std::process::id()) == Some(false);
        let n = send(&v, false);
        self.0.extend_from_slice(&v[..n]);
        if n != v.len() {
            self.release();
            return Err(if higher {
                "前台为管理员窗口，发键失败。请普通启动目标应用或使用实体键"
            } else {
                "Windows 未完整接受按键，已尝试释放"
            }
            .into());
        }
        Ok(if higher {
            "已发键 · 前台权限较高，请核对输入法响应"
        } else {
            "Windows 已接受按键"
        }
        .into())
    }
    pub fn release(&mut self) -> bool {
        if self.0.is_empty() {
            return true;
        }
        let rev: Vec<_> = self.0.iter().rev().copied().collect();
        let n = send(&rev, true);
        self.0.truncate(rev.len() - n);
        self.0.is_empty()
    }
}
impl Drop for Held {
    fn drop(&mut self) {
        self.release();
    }
}
// Registered on the BLE worker only while the matching remote is online.
// This consumes the system browser-home command, not the keyboard Home key.
pub struct BrowserHome(std::marker::PhantomData<std::rc::Rc<()>>);
impl BrowserHome {
    const ID: i32 = 0x5B41;
    pub fn acquire() -> Result<Self, String> {
        unsafe {
            if RegisterHotKey(null_mut(), Self::ID, MOD_NOREPEAT, VK_BROWSER_HOME as u32) == 0 {
                return Err(format!(
                    "浏览器主页注册失败：{}",
                    std::io::Error::last_os_error()
                ));
            }
        }
        Ok(Self(std::marker::PhantomData))
    }
    pub fn drain(&self) -> bool {
        let mut msg = MSG::default();
        let mut seen = false;
        unsafe {
            while PeekMessageW(&mut msg, -1isize as _, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                seen |= msg.wParam == Self::ID as usize;
            }
        }
        seen
    }
}
impl Drop for BrowserHome {
    fn drop(&mut self) {
        unsafe {
            UnregisterHotKey(null_mut(), Self::ID);
        }
        self.drain();
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn axes() {
        assert_eq!(wheel_code("wheel_left"), Some((MOUSEEVENTF_HWHEEL, -120)));
        assert_eq!(wheel_code("WHEEL_DOWN"), Some((MOUSEEVENTF_WHEEL, -120)));
        assert_eq!(wheel_code("ALT+TAB"), None);
    }
    #[test]
    fn duplicates() {
        assert_eq!(parse("ctrl + LWIN + Win").unwrap(), vec![162, 91]);
        assert_eq!(parse("win+BACKSLASH").unwrap(), vec![91, 220]);
        assert_eq!(parse("RAlt").unwrap(), vec![165]);
    }
    #[test]
    fn rejects() {
        for s in ["", "+", "A+B", "F25", "CTRL+?", "Win+"] {
            assert!(parse(s).is_err())
        }
    }
}
