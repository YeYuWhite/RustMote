use serde::{Deserialize, Serialize};
use std::{fs, path::PathBuf};
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Config {
    pub address: String,
    pub shortcut: String,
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
        .join("RustMote/config.json")
}
impl Config {
    pub fn read() -> Self {
        fs::read(path())
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default()
    }
    pub fn validate(&self) -> Result<(), String> {
        addr(&self.address)?;
        if !self.audio_only {
            crate::hotkey::parse(&self.shortcut)?;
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
