use std::sync::mpsc::SyncSender;
use windows::{
    core::{Error, Result, GUID},
    Devices::{
        Bluetooth::{GenericAttributeProfile::*, *},
        Enumeration::DeviceInformation,
        HumanInterfaceDevice::{HidDevice, HidInputReportReceivedEventArgs},
    },
    Foundation::TypedEventHandler,
    Storage::{
        FileAccessMode,
        Streams::{DataReader, DataWriter, IBuffer},
    },
    Win32::System::WinRT::*,
};
pub enum Packet {
    Audio(Vec<u8>),
    State(Vec<u8>),
    Key(u16),
    RawKey(u16),
}
pub const BUTTONS: [(&str, u16); 14] = [
    ("上", 0x42),
    ("下", 0x43),
    ("左", 0x44),
    ("右", 0x45),
    ("确认", 0x41),
    ("返回", 0x224),
    ("主页", 0x223),
    ("音量 +", 0xe9),
    ("音量 −", 0xea),
    ("静音", 0xe2),
    ("YouTube", 0x77),
    ("Netflix", 0x78),
    ("电源", 0x19e),
    ("信号源", 0x189),
];
// Some consumer reports carry more than one 16-bit usage. Prefer a direction
// over Home while both are down, irrespective of slot order.
pub fn consumer_usage(bytes: &[u8]) -> u16 {
    let codes = bytes
        .as_chunks::<2>()
        .0
        .iter()
        .copied()
        .map(u16::from_le_bytes);
    primary_usage(codes)
}
fn primary_usage(codes: impl Iterator<Item = u16>) -> u16 {
    let mut first = 0;
    for code in codes {
        if code == 0 {
            continue;
        }
        if first == 0 {
            first = code;
        }
        if first != 0x223 || matches!(code, 0x44 | 0x45) {
            return code;
        }
    }
    first
}
#[test]
fn combined_usages() {
    assert_eq!(consumer_usage(&[35, 2, 68, 0]), 0x44);
    assert_eq!(consumer_usage(&[35, 2, 69, 0]), 0x45);
    assert_eq!(consumer_usage(&[0, 0, 35, 2, 69, 0]), 0x45);
    assert_eq!(primary_usage([0x223, 0x45].into_iter()), 0x45);
    assert_eq!(consumer_usage(&[69, 0, 35, 2]), 0x45);
    assert_eq!(consumer_usage(&[35, 2]), 0x223);
    assert_eq!(consumer_usage(&[0, 0]), 0);
}
pub struct Apartment;
impl Apartment {
    pub fn init() -> Result<Self> {
        unsafe {
            RoInitialize(RO_INIT_MULTITHREADED)?;
        }
        Ok(Self)
    }
}
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
pub fn discover() -> Result<Vec<(String, String)>> {
    let list = DeviceInformation::FindAllAsyncAqsFilter(
        &BluetoothLEDevice::GetDeviceSelectorFromPairingState(true)?,
    )?
    .join()?;
    let mut peers = vec![];
    for info in list {
        let name = info.Name()?.to_string();
        let id = info.Id()?.to_string();
        let suffix = id.rsplit('-').next().unwrap_or("");
        if let Ok(a) = crate::config::addr(suffix) {
            let t = format!("{a:012X}");
            let mac = (0..6)
                .map(|i| &t[i * 2..i * 2 + 2])
                .collect::<Vec<_>>()
                .join(":");
            peers.push((name, mac));
        }
    }
    peers.sort_by_key(|(name, _)| !name.to_ascii_lowercase().contains("remote"));
    Ok(peers)
}
fn id(n: u128) -> GUID {
    GUID::from_u128(0xab5e0000_5a21_4f05_bc7d_af01f617b664 | (n << 96))
}
fn bytes(buf: IBuffer) -> Result<Vec<u8>> {
    let mut b = vec![0; buf.Length()?.min(512) as usize];
    DataReader::FromBuffer(&buf)?.ReadBytes(&mut b)?;
    Ok(b)
}
fn success(s: GattCommunicationStatus) -> Result<()> {
    if s == GattCommunicationStatus::Success {
        Ok(())
    } else {
        Err(Error::new(
            windows::core::HRESULT(0x80004005u32 as i32),
            format!("蓝牙 GATT 状态 {}", s.0),
        ))
    }
}
fn characteristic(s: &GattDeviceService, n: u128) -> Result<GattCharacteristic> {
    let r = s
        .GetCharacteristicsWithCacheModeAsync(BluetoothCacheMode::Uncached)?
        .join()?;
    success(r.Status()?).map_err(|e| Error::new(e.code(), format!("枚举特征 {n}: {e}")))?;
    r.Characteristics()?
        .into_iter()
        .find(|c| c.Uuid() == Ok(id(n)))
        .ok_or_else(|| Error::new(windows::core::HRESULT(-1), format!("缺少 ATVV 特征 {n}")))
}
struct Sub(GattCharacteristic, i64);
impl Drop for Sub {
    fn drop(&mut self) {
        let _ = self.0.RemoveValueChanged(self.1);
    }
}
fn notify(c: GattCharacteristic, tx: SyncSender<Packet>, audio: bool) -> Result<Sub> {
    let token = c.ValueChanged(&TypedEventHandler::<
        GattCharacteristic,
        GattValueChangedEventArgs,
    >::new(move |_, e| {
        let v = bytes(e.ok()?.CharacteristicValue()?)?;
        let _ = tx.try_send(if audio {
            Packet::Audio(v)
        } else {
            Packet::State(v)
        });
        Ok(())
    }))?;
    let sub = Sub(c, token);
    success(
        sub.0
            .WriteClientCharacteristicConfigurationDescriptorAsync(
                GattClientCharacteristicConfigurationDescriptorValue::Notify,
            )?
            .join()?,
    )
    .map_err(|e| {
        Error::new(
            e.code(),
            format!("订阅 {}：{e}", if audio { "音频" } else { "状态" }),
        )
    })?;
    Ok(sub)
}
fn battery(dev: &BluetoothLEDevice) -> Result<u8> {
    let svc = dev
        .GetGattServicesForUuidAsync(GUID::from_u128(0x0000180f_0000_1000_8000_00805f9b34fb))?
        .join()?
        .Services()?
        .GetAt(0)?;
    let c = svc
        .GetCharacteristicsForUuidAsync(GUID::from_u128(0x00002a19_0000_1000_8000_00805f9b34fb))?
        .join()?
        .Characteristics()?
        .GetAt(0)?;
    let r = c.ReadValueAsync()?.join()?;
    success(r.Status()?)?;
    let b = DataReader::FromBuffer(&r.Value()?)?.ReadByte()?;
    let _ = svc.Close();
    Ok(b)
}
struct Hid(HidDevice, i64);
impl Drop for Hid {
    fn drop(&mut self) {
        let _ = self.0.RemoveInputReportReceived(self.1);
        let _ = self.0.Close();
    }
}
fn hid(a: u64, tx: SyncSender<Packet>) -> Result<Option<Hid>> {
    let list = DeviceInformation::FindAllAsyncAqsFilter(&HidDevice::GetDeviceSelectorVidPid(
        12, 1, 0x18d1, 0x9450,
    )?)?
    .join()?;
    for info in list {
        let name = info.Id()?;
        if !name
            .to_string()
            .to_uppercase()
            .contains(&format!("{a:012X}"))
        {
            continue;
        }
        let d = HidDevice::FromIdAsync(&name, FileAccessMode::Read)?.join()?;
        let token = d.InputReportReceived(&TypedEventHandler::<
            HidDevice,
            HidInputReportReceivedEventArgs,
        >::new(move |_, e| {
            let report = e.ok()?.Report()?;
            let b = bytes(report.Data()?)?;
            let code = match b.as_slice() {
                [2, _, _, ..] => consumer_usage(&b[1..]),
                data if report.Id()? == 2 && data.len() >= 2 && data.len().is_multiple_of(2) => {
                    consumer_usage(data)
                }
                _ => primary_usage(
                    report
                        .ActivatedBooleanControls()?
                        .into_iter()
                        .filter(|c| c.UsagePage() == Ok(12))
                        .filter_map(|c| c.UsageId().ok()),
                ),
            };
            let _ = tx.try_send(Packet::Key(code));
            Ok(())
        }))?;
        return Ok(Some(Hid(d, token)));
    }
    Ok(None)
}
pub struct Link {
    dev: BluetoothLEDevice,
    svc: GattDeviceService,
    session: GattSession,
    subs: Vec<Sub>,
    ctrl: GattCharacteristic,
    host_open: std::cell::Cell<bool>,
    _hid: Option<Hid>,
    _consumer: Option<crate::consumer::Consumer>,
    pub hid_note: String,
    pub battery: Option<u8>,
}
impl Drop for Link {
    fn drop(&mut self) {
        if self.host_open.get() {
            let _ = self.mic_close();
        }
        self.subs.clear();
        let _ = self.svc.Close();
        let _ = self.session.SetMaintainConnection(false);
        let _ = self.session.Close();
        let _ = self.dev.Close();
    }
}
impl Link {
    fn command(&self, bytes: &[u8]) -> Result<()> {
        let writer = DataWriter::new()?;
        writer.WriteBytes(bytes)?;
        let op = self.ctrl.WriteValueWithOptionAsync(
            &writer.DetachBuffer()?,
            GattWriteOption::WriteWithoutResponse,
        )?;
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(750);
        // WinRT Started==0. Do not indefinitely block the key-release watchdog.
        while op.Status()?.0 == 0 {
            if std::time::Instant::now() >= deadline {
                let _ = op.Cancel();
                return Err(Error::new(
                    windows::core::HRESULT(0x800705B4u32 as i32),
                    "ATVV control write timed out",
                ));
            }
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        success(op.GetResults()?)
    }
    pub fn mic_open(&self, capture: bool) -> Result<()> {
        // Mark before sending: even an inconclusive write needs best-effort close.
        self.host_open.set(true);
        self.command(&[0x0C, u8::from(capture)])
    }
    pub fn mic_close(&self) -> Result<()> {
        let result = self.command(&[0x0D, 0x00]);
        if result.is_ok() {
            self.host_open.set(false);
        }
        result
    }
    pub fn alive(&self) -> bool {
        self.dev.ConnectionStatus() == Ok(BluetoothConnectionStatus::Connected)
    }
    pub fn open(a: u64, enable_hid: bool, tx: SyncSender<Packet>) -> Result<Self> {
        let dev = BluetoothLEDevice::FromBluetoothAddressWithBluetoothAddressTypeAsync(
            a,
            BluetoothAddressType::Public,
        )?
        .join()?;
        let session = GattSession::FromDeviceIdAsync(&dev.BluetoothDeviceId()?)?.join()?;
        session.SetMaintainConnection(true)?;
        let r = dev
            .GetGattServicesWithCacheModeAsync(BluetoothCacheMode::Uncached)?
            .join()?;
        success(r.Status()?).map_err(|e| Error::new(e.code(), format!("发现服务: {e}")))?;
        let svc = r
            .Services()?
            .into_iter()
            .find(|s| s.Uuid() == Ok(id(1)))
            .ok_or_else(|| Error::new(windows::core::HRESULT(-1), "未发现 ATVV 服务"))?;
        let ctrl = characteristic(&svc, 2)?;
        let level = battery(&dev).ok().filter(|v| *v <= 100);
        let (extra, mut note) = if enable_hid {
            match hid(a, tx.clone()) {
                Ok(Some(x)) => (Some(x), "已打开 HID，等待实际按键".to_string()),
                Ok(None) => (None, "系统未公开匹配的 HID 集合".into()),
                Err(e) => (None, format!("HID 不可用：{e}")),
            }
        } else {
            (None, "未启用".into())
        };
        let consumer = if enable_hid {
            crate::consumer::Consumer::open(a, tx.clone())
        } else {
            None
        };
        if consumer.is_some() {
            note.push_str(" · Raw Input 就绪");
        }
        let audio = notify(characteristic(&svc, 3)?, tx.clone(), true)?;
        let status = notify(characteristic(&svc, 4)?, tx, false)?;
        let writer = DataWriter::new()?;
        writer.WriteBytes(&[10, 1, 0, 0, 3, 3])?;
        success(
            ctrl.WriteValueWithOptionAsync(
                &writer.DetachBuffer()?,
                GattWriteOption::WriteWithoutResponse,
            )?
            .join()?,
        )
        .map_err(|e| Error::new(e.code(), format!("协议握手：{e}")))?;
        Ok(Self {
            dev,
            svc,
            session,
            subs: vec![audio, status],
            ctrl,
            host_open: std::cell::Cell::new(false),
            _hid: extra,
            _consumer: consumer,
            hid_note: note,
            battery: level,
        })
    }
}
