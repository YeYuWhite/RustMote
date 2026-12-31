use std::{mem::size_of, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    Security::*,
    System::Threading::*,
    UI::{Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};
pub const MOUSE: [(&str, &str); 5] = [
    ("WHEEL_UP", "滚轮向上"),
    ("WHEEL_DOWN", "滚轮向下"),
    ("MOUSE_LEFT", "鼠标左键"),
    ("MOUSE_RIGHT", "鼠标右键"),
    ("MOUSE_MIDDLE", "鼠标中键"),
];
pub fn mouse_button(s: &str) -> Option<(u32, u32)> {
    Some(match s.trim().to_ascii_uppercase().as_str() {
        "MOUSE_LEFT" => (MOUSEEVENTF_LEFTDOWN, MOUSEEVENTF_LEFTUP),
        "MOUSE_RIGHT" => (MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP),
        "MOUSE_MIDDLE" => (MOUSEEVENTF_MIDDLEDOWN, MOUSEEVENTF_MIDDLEUP),
        _ => return None,
    })
}
#[test]
fn mouse_pairs() {
    for (key, _) in MOUSE {
        assert_ne!(wheel_code(key).is_some(), mouse_button(key).is_some())
    }
    assert_eq!(
        mouse_button("MOUSE_RIGHT"),
        Some((MOUSEEVENTF_RIGHTDOWN, MOUSEEVENTF_RIGHTUP))
    );
}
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
pub fn modifiers() -> String {
    [
        (162, "CTRL"),
        (163, "RCTRL"),
        (164, "ALT"),
        (165, "RALT"),
        (160, "SHIFT"),
        (161, "RSHIFT"),
        (91, "LWIN"),
        (92, "RWIN"),
    ]
    .into_iter()
    .filter_map(|(vk, name)| (unsafe { GetKeyState(vk) } < 0).then_some(name))
    .collect::<Vec<_>>()
    .join(" + ")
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
        "INSERT" => 45,
        "COMMA" | "," => 188,
        "PERIOD" | "." => 190,
        "MINUS" | "-" => 189,
        "EQUALS" | "=" | "PLUS" => 187,
        "SLASH" | "/" => 191,
        "SEMICOLON" | ";" => 186,
        "BACKTICK" => 192,
        "OPENBRACKET" | "[" => 219,
        "CLOSEBRACKET" | "]" => 221,
        "QUOTE" => 222,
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
    if out.len() > 5
        || out[..out.len() - 1]
            .iter()
            .any(|k| !matches!(k, 91 | 92 | 160..=165))
    {
        return Err("最多五个键，主键放在最后".into());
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
#[cfg(test)]
thread_local! {static TEST_KEYS:std::cell::RefCell<Vec<(u16,bool)>>=const{std::cell::RefCell::new(Vec::new())};}
#[cfg(test)]
fn send(v: &[u16], release: bool) -> usize {
    TEST_KEYS.with(|events| events.borrow_mut().extend(v.iter().map(|&k| (k, release))));
    v.len()
}
#[cfg(not(test))]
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
pub struct Held(Vec<u16>, Option<u32>);
impl Held {
    pub fn press_mapping(&mut self, s: &str) -> Result<String, String> {
        if let Some((down, up)) = mouse_button(s) {
            if !self.release() || !wheel((down, 0)) {
                return Err("鼠标操作失败".into());
            }
            self.1 = Some(up);
            Ok("已按下鼠标键".into())
        } else {
            self.press(s)
        }
    }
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
    pub fn start_switcher(&mut self) -> Result<String, String> {
        self.press("ALT + TAB")?;
        Ok("窗口切换".into())
    }
    pub fn switch_step(&mut self, right: bool) -> bool {
        if self.0.as_slice() != [VK_LMENU, VK_TAB] {
            return false;
        }
        let key = if right { VK_RIGHT } else { VK_LEFT };
        if (!cfg!(test) && unsafe { GetAsyncKeyState(key as i32) } < 0) || send(&[key], false) != 1
        {
            return false;
        }
        self.0.push(key);
        true
    }
    pub fn finish_step(&mut self) -> bool {
        if let [VK_LMENU, VK_TAB, key @ (VK_LEFT | VK_RIGHT)] = self.0.as_slice() {
            if send(&[*key], true) != 1 {
                return false;
            }
            self.0.pop();
        }
        true
    }
    pub fn release(&mut self) -> bool {
        if let Some(up) = self.1 {
            if !wheel((up, 0)) {
                return false;
            }
            self.1 = None;
        }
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
// Each registration belongs to the BLE worker and ends with its session.
fn default_key(usage: u16, home: bool) -> Option<u16> {
    Some(match usage {
        0x223 if home => VK_BROWSER_HOME,
        0x224 => VK_BROWSER_BACK,
        0xe9 => VK_VOLUME_UP,
        0xea => VK_VOLUME_DOWN,
        0xe2 => VK_VOLUME_MUTE,
        _ => return None,
    })
}
fn mapped_keys(c: &crate::config::Config) -> impl Iterator<Item = (&'static str, u16)> + '_ {
    crate::radio::BUTTONS
        .iter()
        .zip(&c.maps)
        .enumerate()
        .filter_map(|(i, (&(label, usage), binding))| {
            if !c.hid
                || (binding.trim().is_empty() && c.alt_button != Some(i))
                || (usage != 0x223 && !c.block_media)
            {
                return None;
            }
            default_key(usage, c.block_home).map(|vk| (label, vk))
        })
}
#[derive(Default)]
pub struct Guards {
    alt_home: bool,
    keys: Vec<u16>,
    thread: std::marker::PhantomData<std::rc::Rc<()>>,
}
impl Guards {
    const BASE: i32 = 0x5B00;
    pub fn acquire(&mut self, c: &crate::config::Config) -> String {
        let mut active = vec![];
        let mut failed = vec![];
        for (label, vk) in mapped_keys(c) {
            if unsafe {
                RegisterHotKey(
                    null_mut(),
                    Self::BASE + vk as i32,
                    if vk == VK_BROWSER_HOME {
                        0
                    } else {
                        MOD_NOREPEAT
                    },
                    vk as u32,
                )
            } == 0
            {
                failed.push(format!("{label} ({})", std::io::Error::last_os_error()));
            } else {
                self.keys.push(vk);
                if vk == VK_BROWSER_HOME && modifier_masks(&c.maps[6]).contains(&MOD_ALT) {
                    self.alt_home =
                        unsafe { RegisterHotKey(null_mut(), 0x5D01, MOD_ALT, vk as u32) } != 0;
                    if !self.alt_home {
                        failed.push("Alt + 主页".into());
                    }
                }
                active.push(label)
            }
        }
        let mut status = active.join("、");
        if !failed.is_empty() {
            status.push_str(&format!("  未拦截：{}", failed.join("、")))
        }
        status
    }
    pub fn safe_alt(&self, usage: u16) -> bool {
        // For OS-visible media/Home keys require the user's existing interception
        // setting and successful binding, never silently change OS behavior.
        default_key(usage, true).is_none() || self.covers(usage)
    }
    pub fn covers(&self, usage: u16) -> bool {
        default_key(usage, true).is_some_and(|vk| self.keys.contains(&vk))
    }
    pub fn hold(&self, usage: u16, binding: &str) -> Option<HeldGuard> {
        HeldGuard::acquire(usage, binding, self.alt_home && usage == 0x223)
    }
    pub fn drain(&self) -> u32 {
        if self.keys.is_empty() {
            return 0;
        }
        let mut msg = MSG::default();
        let mut homes = 0;
        unsafe {
            while PeekMessageW(&mut msg, -1isize as _, WM_HOTKEY, WM_HOTKEY, PM_REMOVE) != 0 {
                if (msg.lParam as u32 >> 16) == VK_BROWSER_HOME as u32 {
                    homes += 1;
                }
            }
        }
        homes
    }
}
impl Drop for Guards {
    fn drop(&mut self) {
        if self.alt_home {
            unsafe {
                UnregisterHotKey(null_mut(), 0x5D01);
            }
        }
        for vk in &self.keys {
            unsafe {
                UnregisterHotKey(null_mut(), Self::BASE + *vk as i32);
            }
        }
        self.drain();
    }
}
#[test]
fn guards_follow_bindings() {
    let mut c = crate::config::Config {
        hid: true,
        block_home: true,
        ..Default::default()
    };
    let keys = |c: &crate::config::Config| mapped_keys(c).map(|(_, v)| v).collect::<Vec<_>>();
    assert!(keys(&c).is_empty());
    c.maps.fill("A".into());
    assert_eq!(
        keys(&c),
        [
            VK_BROWSER_BACK,
            VK_BROWSER_HOME,
            VK_VOLUME_UP,
            VK_VOLUME_DOWN,
            VK_VOLUME_MUTE
        ]
    );
    c.maps[7].clear();
    c.block_home = false;
    assert_eq!(keys(&c), [VK_BROWSER_BACK, VK_VOLUME_DOWN, VK_VOLUME_MUTE]);
    c.block_media = false;
    assert!(keys(&c).is_empty());
    c.block_media = true;
    c.hid = false;
    assert!(keys(&c).is_empty());
}
// Cover only the modifier combinations generated by the current held action.
fn modifier_masks(binding: &str) -> Vec<u32> {
    let mut masks = Vec::new();
    let mut mask = 0;
    for key in parse(binding).unwrap_or_default() {
        let flag = match key {
            160 | 161 => MOD_SHIFT,
            162 | 163 => MOD_CONTROL,
            164 | 165 => MOD_ALT,
            91 | 92 => MOD_WIN,
            _ => continue,
        };
        if mask & flag == 0 {
            mask |= flag;
            masks.push(mask)
        }
    }
    masks
}
#[derive(Default)]
pub struct HeldGuard(Vec<i32>, std::marker::PhantomData<std::rc::Rc<()>>);
impl HeldGuard {
    fn acquire(usage: u16, binding: &str, alt_covered: bool) -> Option<Self> {
        let vk = default_key(usage, true)?;
        let mut guard = Self::default();
        for mask in modifier_masks(binding) {
            if alt_covered && mask == MOD_ALT {
                continue;
            }
            let id = 0x5C00 + mask as i32;
            if unsafe { RegisterHotKey(null_mut(), id, mask | MOD_NOREPEAT, vk as u32) } == 0 {
                return None;
            }
            guard.0.push(id);
        }
        Some(guard)
    }
}
impl Drop for HeldGuard {
    fn drop(&mut self) {
        for id in &self.0 {
            unsafe {
                UnregisterHotKey(null_mut(), *id);
            }
        }
    }
}
#[test]
fn held_modifiers() {
    assert_eq!(modifier_masks("alt+tab"), [MOD_ALT]);
    assert_eq!(
        modifier_masks("RCTRL+SHIFT+L"),
        [MOD_CONTROL, MOD_CONTROL | MOD_SHIFT]
    );
    assert_eq!(modifier_masks("win+1"), [MOD_WIN]);
    assert!(modifier_masks("LEFT").is_empty());
}
// Cancellation is only for the exact newly-created SayHand input window
// associated with this explicit optional F-key session. Never send global Esc.
pub struct DraftTarget {
    before: windows_sys::Win32::Foundation::HWND,
    target: Option<(windows_sys::Win32::Foundation::HWND, u32, u32)>,
    born: std::time::Instant,
}
impl DraftTarget {
    pub fn new() -> Self {
        Self {
            before: unsafe { FindWindowW(windows_sys::w!("sayhand line"), std::ptr::null()) },
            target: None,
            born: std::time::Instant::now(),
        }
    }
    pub fn can_start(&self) -> bool {
        self.before.is_null()
    }
    fn identify(h: windows_sys::Win32::Foundation::HWND) -> Option<(u32, u32)> {
        unsafe {
            if h.is_null() || GetForegroundWindow() != h {
                return None;
            }
            let mut class = [0u16; 64];
            let n = GetClassNameW(h, class.as_mut_ptr(), class.len() as i32);
            if n <= 0
                || String::from_utf16_lossy(&class[..n as usize]) != "sayhand line"
                || FindWindowExW(
                    h,
                    std::ptr::null_mut(),
                    windows_sys::w!("EDIT"),
                    std::ptr::null(),
                )
                .is_null()
            {
                return None;
            }
            let mut pid = 0;
            let tid = GetWindowThreadProcessId(h, &mut pid);
            if tid == 0 || pid == 0 {
                return None;
            }
            let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if proc.is_null() {
                return None;
            }
            let mut name = [0u16; 1024];
            let mut len = name.len() as u32;
            let ok = QueryFullProcessImageNameW(proc, 0, name.as_mut_ptr(), &mut len);
            CloseHandle(proc);
            if ok == 0
                || !std::path::Path::new(&String::from_utf16_lossy(&name[..len as usize]))
                    .file_name()
                    .is_some_and(|s| s.eq_ignore_ascii_case("sayhand.exe"))
            {
                return None;
            }
            Some((tid, pid))
        }
    }
    pub fn observe(&mut self) {
        if self.target.is_some()
            || !self.before.is_null()
            || self.born.elapsed() > std::time::Duration::from_millis(1500)
        {
            return;
        }
        let h = unsafe { GetForegroundWindow() };
        if let Some((tid, pid)) = Self::identify(h) {
            self.target = Some((h, tid, pid));
        }
    }
    pub fn cancel(&mut self) -> bool {
        self.observe();
        let Some((h, tid, pid)) = self.target.take() else {
            return false;
        };
        if Self::identify(h) != Some((tid, pid)) {
            return false;
        }
        if unsafe { PostThreadMessageW(tid, WM_QUIT, 0, 0) } == 0 {
            return false;
        }
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(300);
        while unsafe { IsWindow(h) } != 0 && std::time::Instant::now() < deadline {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        unsafe { IsWindow(h) == 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn both_directions_keep_tab_until_release() {
        TEST_KEYS.with(|events| events.borrow_mut().clear());
        let mut button = Held(vec![VK_LMENU, VK_TAB], None);
        for right in [false, true, true] {
            assert!(button.switch_step(right));
            assert!(button.finish_step());
            assert_eq!(button.0, [VK_LMENU, VK_TAB]);
        }
        assert!(button.release());
        TEST_KEYS.with(|events| {
            assert_eq!(
                *events.borrow(),
                [
                    (VK_LEFT, false),
                    (VK_LEFT, true),
                    (VK_RIGHT, false),
                    (VK_RIGHT, true),
                    (VK_RIGHT, false),
                    (VK_RIGHT, true),
                    (VK_TAB, true),
                    (VK_LMENU, true)
                ]
            )
        });
    }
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
