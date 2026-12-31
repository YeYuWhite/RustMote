use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub address: String,
    pub shortcut: String,
    pub output: String,
    pub source_usage: Option<u16>,
    pub gain: f32,
    pub agc: bool,
    pub tap: bool,
    pub delay: u32,
    pub auto: bool,
    pub hid: bool,
    #[serde(deserialize_with = "maps")]
    pub maps: [String; 14],
    pub hold: [bool; 14],
    pub theme: u8,
    pub accent: u8,
    pub block_home: bool,
    pub block_media: bool,
    pub audio_only: bool,
    pub alt_button: Option<usize>,
    pub alt_shortcut: String,
    pub alt_capture: bool,
    pub alt_verify_only: bool,
}
fn maps<'de, D: serde::Deserializer<'de>>(d: D) -> Result<[String; 14], D::Error> {
    let v = Vec::<String>::deserialize(d)?;
    let mut result: [String; 14] = Default::default();
    for (dst, src) in result.iter_mut().zip(v) {
        *dst = src;
    }
    Ok(result)
}
impl Default for Config {
    fn default() -> Self {
        Self {
            address: String::new(),
            shortcut: "CTRL + LWIN".into(),
            output: String::new(),
            source_usage: None,
            gain: 4.,
            agc: true,
            tap: false,
            delay: 180,
            auto: false,
            theme: 0,
            accent: 0,
            block_home: false,
            block_media: true,
            hid: false,
            maps: Default::default(),
            hold: std::array::from_fn(|i| i != 6),
            audio_only: false,
            alt_button: None,
            alt_shortcut: "F24".into(),
            alt_capture: true,
            alt_verify_only: true,
        }
    }
}
pub fn addr(s: &str) -> Result<u64, String> {
    let t = s.trim().replace([':', '-'], "");
    if t.len() == 12 && t.bytes().all(|b| b.is_ascii_hexdigit()) {
        if let Ok(a) = u64::from_str_radix(&t, 16) {
            if a > 0 {
                return Ok(a);
            }
        }
    }
    Err("请输入配对遥控器的 12 位蓝牙地址".into())
}
pub fn path() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA"))
        .join("RustMote-ExtraVoicePreview/config.json")
}
impl Config {
    pub fn usage(&self, code: u16) -> u16 {
        if code != 0
            && (code == 0x0089 || self.source_usage == Some(code))
            && !crate::radio::BUTTONS.iter().any(|b| b.1 == code)
        {
            0x189
        } else {
            code
        }
    }
    pub fn desktop_preset(&mut self) {
        self.hid = true;
        for (i, key, hold) in [
            (0, "WHEEL_UP", true),
            (1, "WHEEL_DOWN", true),
            (2, "LEFT", true),
            (3, "RIGHT", true),
            (4, "ENTER", false),
            (6, "ALT + TAB", true),
        ] {
            if self.maps[i].trim().is_empty() {
                self.maps[i] = key.into();
                self.hold[i] = hold;
                if i == 6 {
                    self.block_home = true;
                }
            }
        }
    }
    pub fn read() -> Self {
        match fs::read(path()) {
            Ok(data) => serde_json::from_slice(&data).unwrap_or_default(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let mut c = Self::default();
                c.desktop_preset();
                c
            }
            Err(_) => Self::default(),
        }
    }
    pub fn validate(&self) -> Result<(), String> {
        addr(&self.address)?;
        if !self.audio_only {
            crate::hotkey::parse(&self.shortcut)?;
        }
        if let Some(i) = self.alt_button {
            if i >= crate::radio::BUTTONS.len() || !self.hid {
                return Err("第二语音键需要启用按键映射并选择有效实体键".into());
            }
            if !crate::alt_ptt::safe_output(&self.alt_shortcut)
                || crate::hotkey::parse(&self.alt_shortcut).is_err()
            {
                return Err("第二语音输出仅支持单个 F13–F24".into());
            }
            if !self.alt_verify_only
                && !self.audio_only
                && crate::hotkey::parse(&self.shortcut).ok()
                    == crate::hotkey::parse(&self.alt_shortcut).ok()
            {
                return Err("两个语音快捷键不能相同".into());
            }
        }
        if !(0.25..=10.).contains(&self.gain) || self.delay > 600 {
            return Err("增益或缓冲超出范围".into());
        }
        for m in &self.maps {
            if !m.trim().is_empty()
                && crate::hotkey::wheel_code(m).is_none()
                && crate::hotkey::mouse_button(m).is_none()
            {
                crate::hotkey::parse(m)?;
            }
        }
        Ok(())
    }
    pub fn save(&self) -> Result<(), String> {
        self.validate()?;
        self.save_appearance()
    }
    pub fn save_appearance(&self) -> Result<(), String> {
        let p = path();
        let tmp = p.with_extension("tmp");
        let save = || -> std::io::Result<()> {
            fs::create_dir_all(p.parent().unwrap())?;
            fs::write(&tmp, serde_json::to_vec_pretty(self)?)?;
            fs::rename(tmp, p)
        };
        save().map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn source_alias() {
        let fresh = Config::default();
        for code in [0x0089, 0x0189] {
            assert_eq!(fresh.usage(code), crate::radio::BUTTONS[13].1);
        }
        let mut c = Config {
            source_usage: Some(0x82),
            ..Default::default()
        };
        assert_eq!(c.usage(0x82), 0x189);
        assert_eq!(c.usage(0), 0);
        c.source_usage = Some(0x41);
        assert_eq!(c.usage(0x41), 0x41);
    }
    #[test]
    fn desktop_preset_preserves_custom_bindings() {
        let mut c = Config {
            address: "123456789ABC".into(),
            shortcut: "F8".into(),
            ..Default::default()
        };
        c.maps[2] = "F3".into();
        c.hold[2] = false;
        c.desktop_preset();
        assert!(c.hid && c.block_home && c.hold[6] && !c.hold[4] && !c.hold[2]);
        assert_eq!(
            &c.maps[..7],
            [
                "WHEEL_UP",
                "WHEEL_DOWN",
                "F3",
                "RIGHT",
                "ENTER",
                "",
                "ALT + TAB"
            ]
        );
        assert_eq!(c.shortcut, "F8");
        assert!(c.validate().is_ok());
        let saved = c.clone();
        c.desktop_preset();
        assert_eq!(saved, c);
    }
    #[test]
    fn migration() {
        let c: Config = serde_json::from_str(
            r#"{"maps":["","","","","","","alt+tab","","","",""],"auto":true}"#,
        )
        .unwrap();
        assert_eq!(c.maps[6], "alt+tab");
        assert!(c.hold[0] && !c.hold[6]);
        let mut edited = c.clone();
        edited.hold[0] = false;
        edited.hold[6] = true;
        assert_eq!(
            serde_json::from_str::<Config>(&serde_json::to_string(&edited).unwrap()).unwrap(),
            edited
        );
        assert_eq!(c.maps[11], "");
        assert!(c.auto);
        assert!(!c.block_home);
        assert!(c.block_media);
    }
    #[test]
    fn address() {
        assert_eq!(addr("11:22:33:44:55:66").unwrap(), 0x112233445566);
        assert!(addr("000000000000").is_err());
        assert!(addr("123").is_err());
    }
}
