//! One-shot selection for the original black ATVV voice key.
//! Only reads a specified SayHand executable's window identity, user/session,
//! and the two public opt-in hotkey fields. No IPC or keyboard observation.
use std::{io::BufRead, path::Path};

#[derive(Debug, PartialEq, Eq)]
pub struct Route {
    pub key: Option<String>,
    pub tap: bool,
    pub priority: bool,
}
/// The caller invokes this once at the original press site, never on audio
/// packets, repeated starts during the existing tail, or release.
pub fn choose(
    audio_only: bool,
    enabled: bool,
    original: &str,
    tap: bool,
    trusted: impl FnOnce() -> bool,
) -> Route {
    if audio_only {
        return Route {
            key: None,
            tap: false,
            priority: false,
        };
    }
    if enabled && trusted() {
        Route {
            key: Some("F24".into()),
            tap: false,
            priority: true,
        }
    } else {
        Route {
            key: Some(original.into()),
            tap,
            priority: false,
        }
    }
}

/// Read only the two relevant settings. All other lines are discarded, never
/// returned, included in diagnostic text, or interpreted as data.
fn hotkeys<R: BufRead>(mut file: R) -> bool {
    let (mut inside, mut enabled, mut key) = (false, None, None);
    let mut line = String::new();
    loop {
        line.clear();
        match file.read_line(&mut line) {
            Ok(0) => break,
            Ok(_) => {}
            Err(_) => return false,
        }
        let code = line.trim_start_matches('\u{feff}').trim();
        if code.starts_with('[') {
            if inside {
                break;
            }
            inside = code
                .split('#')
                .next()
                .is_some_and(|s| s.trim() == "[hotkeys]");
            continue;
        }
        if !inside {
            continue;
        }
        let Some((name, value)) = code.split_once('=') else {
            continue;
        };
        let value = value.split('#').next().unwrap_or("").trim();
        match name.trim() {
            "ime_ptt_enabled" => {
                if enabled.is_some() {
                    return false;
                }
                enabled = Some(value == "true");
            }
            "ime_ptt_key" => {
                if key.is_some() {
                    return false;
                }
                key = Some(
                    value.eq_ignore_ascii_case("\"f24\"") || value.eq_ignore_ascii_case("'f24'"),
                );
            }
            _ => {}
        }
    }
    enabled == Some(true) && key != Some(false) // Known SayHand Hotkeys default is F24 when absent.
}

fn same_path(a: &Path, b: &Path) -> bool {
    a.as_os_str()
        .as_encoded_bytes()
        .eq_ignore_ascii_case(b.as_os_str().as_encoded_bytes())
}
fn sayhand_name(path: &Path) -> bool {
    path.file_name()
        .is_some_and(|s| s.eq_ignore_ascii_case("sayhand.exe"))
}
fn candidate_match(expected: &Path, actual: &Path, same_session: bool, same_user: bool) -> bool {
    same_session && same_user && sayhand_name(actual) && same_path(expected, actual)
}

#[cfg(windows)]
mod native {
    use super::*;
    use std::{
        fs,
        io::BufReader,
        path::PathBuf,
        ptr::{null, null_mut},
    };
    use windows_sys::Win32::{
        Foundation::{CloseHandle, HANDLE, HWND},
        Security::{EqualSid, GetTokenInformation, TokenUser, TOKEN_QUERY, TOKEN_USER},
        System::{RemoteDesktop::ProcessIdToSessionId, Threading::*},
        UI::WindowsAndMessaging::*,
    };
    struct Handle(HANDLE);
    impl Drop for Handle {
        fn drop(&mut self) {
            unsafe {
                CloseHandle(self.0);
            }
        }
    }
    fn process(pid: u32) -> Option<Handle> {
        let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        (!h.is_null()).then_some(Handle(h))
    }
    fn session(pid: u32) -> Option<u32> {
        let mut id = 0;
        (unsafe { ProcessIdToSessionId(pid, &mut id) } != 0).then_some(id)
    }
    fn path(process: &Handle) -> Option<PathBuf> {
        let mut b = vec![0u16; 32768];
        let mut len = b.len() as u32;
        if unsafe { QueryFullProcessImageNameW(process.0, 0, b.as_mut_ptr(), &mut len) } == 0 {
            return None;
        }
        use std::os::windows::ffi::OsStringExt;
        Some(PathBuf::from(std::ffi::OsString::from_wide(
            &b[..len as usize],
        )))
    }
    fn user(process: &Handle) -> Option<Vec<usize>> {
        let mut token = null_mut();
        if unsafe { OpenProcessToken(process.0, TOKEN_QUERY, &mut token) } == 0 {
            return None;
        }
        let token = Handle(token);
        let mut bytes = 0;
        unsafe {
            GetTokenInformation(token.0, TokenUser, null_mut(), 0, &mut bytes);
        }
        if bytes == 0 || bytes > 65536 {
            return None;
        }
        // Aligned storage is needed for TOKEN_USER and the SID inside it.
        let mut b = vec![0usize; (bytes as usize).div_ceil(std::mem::size_of::<usize>())];
        if unsafe {
            GetTokenInformation(token.0, TokenUser, b.as_mut_ptr().cast(), bytes, &mut bytes)
        } == 0
        {
            return None;
        }
        Some(b)
    }
    fn same_user(a: &Handle, b: &Handle) -> bool {
        let (Some(a), Some(b)) = (user(a), user(b)) else {
            return false;
        };
        let a = unsafe { &*(a.as_ptr().cast::<TOKEN_USER>()) };
        let b = unsafe { &*(b.as_ptr().cast::<TOKEN_USER>()) };
        !a.User.Sid.is_null()
            && !b.User.Sid.is_null()
            && unsafe { EqualSid(a.User.Sid, b.User.Sid) } != 0
    }

    pub(super) fn trusted(expected: &str) -> bool {
        let expected = Path::new(expected.trim());
        if !expected.is_absolute() || !sayhand_name(expected) {
            return false;
        }
        let Ok(expected) = fs::canonicalize(expected) else {
            return false;
        };
        if !sayhand_name(&expected) || !expected.is_file() {
            return false;
        }
        let me = std::process::id();
        let (Some(my_session), Some(my_process)) = (session(me), process(me)) else {
            return false;
        };
        // Only ask Windows for windows of the exact SayHand ball class. A
        // hostile/unrelated same-name window or different binary is not trusted.
        let mut after: HWND = null_mut();
        for _ in 0..64 {
            let h = unsafe {
                FindWindowExW(null_mut(), after, windows_sys::w!("sayhand ball"), null())
            };
            if h.is_null() {
                return false;
            }
            after = h;
            let mut pid = 0;
            let tid = unsafe { GetWindowThreadProcessId(h, &mut pid) };
            if tid == 0 || pid == 0 || session(pid) != Some(my_session) {
                continue;
            }
            let Some(p) = process(pid) else {
                continue;
            };
            let Some(actual) = path(&p).and_then(|x| fs::canonicalize(x).ok()) else {
                continue;
            };
            if !candidate_match(&expected, &actual, true, same_user(&p, &my_process)) {
                continue;
            }
            // The adjacent settings must be an ordinary file in this exact
            // executable directory, not a redirected config from another app.
            let Some(dir) = expected.parent() else {
                return false;
            };
            let settings = dir.join("settings.toml");
            let Ok(resolved) = fs::canonicalize(&settings) else {
                return false;
            };
            if !same_path(&settings, &resolved) {
                return false;
            }
            let Ok(file) = fs::File::open(&resolved) else {
                return false;
            };
            if !file
                .metadata()
                .is_ok_and(|m| m.is_file() && m.len() <= 256 * 1024)
            {
                return false;
            }
            if !hotkeys(BufReader::new(file)) {
                return false;
            }
            // Ensure the same class-window owner still exists after the read.
            let mut current = 0;
            let current_tid = unsafe { GetWindowThreadProcessId(h, &mut current) };
            return current_tid == tid && current == pid;
        }
        false
    }
}
#[cfg(windows)]
pub fn trusted(expected: &str) -> bool {
    native::trusted(expected)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn off_and_audio_only_do_not_probe() {
        assert_eq!(
            choose(false, false, "CTRL+LWIN", true, || panic!("must not probe")),
            Route {
                key: Some("CTRL+LWIN".into()),
                tap: true,
                priority: false
            }
        );
        assert_eq!(
            choose(true, true, "CTRL+LWIN", true, || panic!("must not probe")),
            Route {
                key: None,
                tap: false,
                priority: false
            }
        );
    }
    #[test]
    fn fallback_original_behavior_and_priority_hold() {
        assert_eq!(
            choose(false, true, "CTRL+LWIN", true, || false),
            Route {
                key: Some("CTRL+LWIN".into()),
                tap: true,
                priority: false
            }
        );
        assert_eq!(
            choose(false, true, "CTRL+LWIN", true, || true),
            Route {
                key: Some("F24".into()),
                tap: false,
                priority: true
            }
        );
    }
    #[test]
    fn only_explicit_matching_settings() {
        let parse = |s: &str| hotkeys(s.as_bytes());
        assert!(parse("[provider]\nsecret='not interpreted'\n[hotkeys]\nime_ptt_enabled = true # opt-in\nime_ptt_key = \"f24\"\n[other]\nkey=5"));
        assert!(!parse(
            "[hotkeys]\nime_ptt_enabled=false\nime_ptt_key='f24'"
        ));
        assert!(!parse("[hotkeys]\nime_ptt_enabled=true\nime_ptt_key='f23'"));
        assert!(!parse("[other]\nime_ptt_enabled=true\nime_ptt_key='f24'"));
        assert!(!parse(
            "[hotkeys]\nime_ptt_enabled=true\nime_ptt_enabled=false\nime_ptt_key='f24'"
        ));
        // The known SayHand version uses F24 if the key field is omitted.
        assert!(parse("\u{feff}[hotkeys]\nime_ptt_enabled=true"));
        assert!(!parse("[hotkeys]\nime_ptt_key='f24'"));
    }
    #[test]
    fn exact_path_not_same_name() {
        assert!(sayhand_name(Path::new("SayHand.exe")));
        assert!(!sayhand_name(Path::new("sayhand.com")));
        assert!(!same_path(
            Path::new("old/sayhand.exe"),
            Path::new("preview/sayhand.exe")
        ));
        assert!(same_path(
            Path::new("preview/sayhand.exe"),
            Path::new("PREVIEW/SayHand.exe")
        ));
        let expected = Path::new("preview/sayhand.exe");
        assert!(!candidate_match(
            expected,
            Path::new("old/sayhand.exe"),
            true,
            true
        ));
        assert!(!candidate_match(expected, expected, false, true));
        assert!(!candidate_match(expected, expected, true, false));
        assert!(candidate_match(expected, expected, true, true));
    }
    #[test]
    fn decision_frozen_for_hold_and_tail() {
        // Model the unchanged engine guard: only State4 with no pending tail
        // selects an output. A resumed tail keeps the actual Held key.
        let mut probes = 0;
        let mut available = true;
        let mut tail = None::<()>;
        let mut retained: Option<Route> = None;
        let mut start = |tail: &mut Option<()>, retained: &mut Option<Route>, available| {
            if tail.take().is_none() {
                *retained = Some(choose(false, true, "CTRL+LWIN", true, || {
                    probes += 1;
                    available
                }));
            }
        };
        start(&mut tail, &mut retained, available);
        assert_eq!(retained.as_ref().unwrap().key.as_deref(), Some("F24"));
        assert!(!retained.as_ref().unwrap().tap);
        tail = Some(());
        available = false;
        start(&mut tail, &mut retained, available);
        assert_eq!(retained.as_ref().unwrap().key.as_deref(), Some("F24"));
        // Existing Held::release clears this key only when the tail ends.
        retained.take();
        start(&mut tail, &mut retained, available);
        assert_eq!(retained.as_ref().unwrap().key.as_deref(), Some("CTRL+LWIN"));
        assert!(retained.as_ref().unwrap().tap);
        assert_eq!(probes, 2);
    }
}
