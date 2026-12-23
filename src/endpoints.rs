//! Windows capture defaults. Do not touch the separate communications role.
use std::{fs, path::PathBuf};
use windows::{
    core::{IUnknown, Interface, GUID, HRESULT, PCWSTR},
    Devices::Enumeration::{DeviceClass, DeviceInformation},
    Win32::{Media::Audio::*, System::Com::*},
};
type Result<T> = std::result::Result<T, String>;
fn err(e: windows::core::Error) -> String {
    e.to_string()
}
fn backup() -> PathBuf {
    crate::config::path().with_file_name("previous-microphone.json")
}
pub fn can_restore() -> bool {
    backup().is_file()
}
fn cable_id() -> Result<String> {
    let list = DeviceInformation::FindAllAsyncDeviceClass(DeviceClass::AudioCapture)
        .map_err(err)?
        .join()
        .map_err(err)?;
    for info in list {
        if crate::audio::microphone(&info.Name().map_err(err)?.to_string()) {
            let path = info.Id().map_err(err)?.to_string();
            if let Some(id) = path
                .split('#')
                .find(|s| s.starts_with("{0.0.1.") && s.ends_with('}'))
            {
                return Ok(id.into());
            }
        }
    }
    Err("找不到可用的 CABLE Output".into())
}
fn defaults(dev: &IMMDeviceEnumerator) -> Result<[String; 2]> {
    let one = |role| unsafe {
        let id = dev
            .GetDefaultAudioEndpoint(eCapture, role)
            .map_err(err)?
            .GetId()
            .map_err(err)?;
        let value = id.to_string().map_err(|e| e.to_string());
        CoTaskMemFree(Some(id.as_ptr().cast()));
        value
    };
    Ok([one(eConsole)?, one(eMultimedia)?])
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
fn validate(dev: &IMMDeviceEnumerator, id: &str) -> Result<()> {
    if !id.starts_with("{0.0.1.") || id.contains(char::from(0)) {
        return Err("不是录音设备".into());
    }
    let w = wide(id);
    let state = unsafe {
        dev.GetDevice(PCWSTR(w.as_ptr()))
            .map_err(err)?
            .GetState()
            .map_err(err)?
    };
    if state != DEVICE_STATE_ACTIVE {
        return Err("原录音设备未连接，请先连接后再恢复".into());
    }
    Ok(())
}
// IPolicyConfig is not a public Windows SDK contract. Use only its exact IID;
// fail without changing settings when the interface is unavailable.
#[repr(C)]
struct PolicyVtable {
    base: windows::core::IUnknown_Vtbl,
    unused: [usize; 10],
    set: unsafe extern "system" fn(*mut std::ffi::c_void, PCWSTR, ERole) -> HRESULT,
}
fn policy() -> Result<IUnknown> {
    unsafe {
        let obj: IUnknown = CoCreateInstance(
            &GUID::from_u128(0x870af99c_171d_4f9e_af0d_e63df40c2bc9),
            None,
            CLSCTX_INPROC_SERVER,
        )
        .map_err(err)?;
        let mut raw = std::ptr::null_mut();
        obj.query(
            &GUID::from_u128(0xf8679f50_850a_41cf_9c72_430f290290c8),
            &mut raw,
        )
        .ok()
        .map_err(err)?;
        Ok(IUnknown::from_raw(raw))
    }
}
fn set(p: &IUnknown, ids: &[String; 2]) -> Result<()> {
    for (role, id) in [eConsole, eMultimedia].into_iter().zip(ids) {
        let w = wide(id);
        unsafe {
            let v = *(p.as_raw() as *const *const PolicyVtable);
            ((*v).set)(p.as_raw(), PCWSTR(w.as_ptr()), role)
                .ok()
                .map_err(err)?;
        }
    }
    Ok(())
}
fn same(a: &[String; 2], b: &[String; 2]) -> bool {
    a.iter().zip(b).all(|(x, y)| x.eq_ignore_ascii_case(y))
}
pub fn change(restore: bool) -> Result<String> {
    let _apt = crate::radio::Apartment::init().map_err(err)?;
    let dev: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }
            .map_err(err)?;
    let before = defaults(&dev)?;
    let target: [String; 2] = if restore {
        serde_json::from_slice(&fs::read(backup()).map_err(|e| e.to_string())?)
            .map_err(|e| e.to_string())?
    } else {
        let id = cable_id()?;
        [id.clone(), id]
    };
    for id in &target {
        validate(&dev, id)?;
    }
    if same(&before, &target) {
        if restore {
            fs::remove_file(backup()).map_err(|e| e.to_string())?;
        }
        return Ok("已经是当前默认麦克风".into());
    }
    let p = policy()?;
    if !restore && !can_restore() {
        fs::create_dir_all(backup().parent().unwrap()).map_err(|e| e.to_string())?;
        fs::write(
            backup(),
            serde_json::to_vec(&before).map_err(|e| e.to_string())?,
        )
        .map_err(|e| e.to_string())?;
    }
    let apply = |ids: &[String; 2]| -> Result<()> {
        set(&p, ids)?;
        for _ in 0..10 {
            std::thread::sleep(std::time::Duration::from_millis(80));
            if defaults(&dev).is_ok_and(|v| same(&v, ids)) {
                return Ok(());
            }
        }
        Err("Windows 未确认更改".into())
    };
    if let Err(e) = apply(&target) {
        return Err(if apply(&before).is_ok() {
            format!("切换失败，已回退：{e}")
        } else {
            format!("请在系统声音设置检查默认麦克风：{e}")
        });
    }
    if restore {
        fs::remove_file(backup()).map_err(|e| e.to_string())?;
        Ok("已恢复原麦克风".into())
    } else {
        Ok("已设为默认麦克风，请让输入法跟随系统默认设备".into())
    }
}
#[test]
#[ignore = "local hardware probe, read-only"]
fn probe() {
    let _apt = crate::radio::Apartment::init().unwrap();
    let dev: IMMDeviceEnumerator =
        unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_INPROC_SERVER) }.unwrap();
    let id = cable_id().unwrap();
    validate(&dev, &id).unwrap();
    let d = defaults(&dev).unwrap();
    println!(
        "default cable={} outputs={} mic={}",
        same(&d, &[id.clone(), id]),
        crate::audio::outputs().len(),
        crate::audio::mic_available()
    );
    let _p = policy().unwrap();
}
