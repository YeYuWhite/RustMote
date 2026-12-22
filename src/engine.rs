use crate::{
    audio::{Decoder, Sink},
    config::{addr, Config},
    hotkey::Held,
    radio::{self, Apartment, Link, Packet, BUTTONS},
};
use std::{
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration as D, Instant},
};
#[derive(Default, Clone)]
pub struct Status {
    pub note: String,
    pub connected: bool,
    pub running: bool,
    pub talking: bool,
    pub level: f32,
    pub frames: u32,
    pub key: String,
    pub battery: Option<u8>,
    pub hid: String,
    pub devices: Vec<(String, String)>,
    pub cable: bool,
    pub last: String,
    pub count: u32,
}
type Shared = Arc<Mutex<Status>>;
pub enum Cmd {
    Connect(Box<Config>),
    Stop,
    Scan,
    Quit,
}
pub struct Engine {
    tx: Sender<Cmd>,
    s: Shared,
    done: Receiver<()>,
}
impl Engine {
    pub fn new() -> Self {
        let (tx, rx) = mpsc::channel();
        let (done_tx, done) = mpsc::channel();
        let s = Shared::default();
        if std::env::args().any(|a| a == "--diagnostics") {
            let shared = Arc::downgrade(&s);
            thread::spawn(move || {
                let mut prev = String::new();
                let dir = crate::config::path();
                let _ = std::fs::create_dir_all(dir.parent().unwrap());
                loop {
                    thread::sleep(D::from_millis(220));
                    let Some(model) = shared.upgrade() else { break };
                    let s = model.lock().unwrap().clone();
                    let line=format!("connected={} talk={} frames={} sessions={} note={} key={} hid={} last={} battery={:?}",s.connected,s.talking,s.frames,s.count,s.note,s.key,s.hid,s.last,s.battery);
                    if line != prev {
                        let _ = std::fs::write(dir.with_file_name("status.log"), &line);
                        prev = line;
                    }
                }
            });
        }
        let state = s.clone();
        thread::spawn(move || {
            run(rx, &state);
            let _ = done_tx.send(());
        });
        Self { tx, s, done }
    }
    pub fn send(&self, c: Cmd) {
        let _ = self.tx.send(c);
    }
    pub fn status(&self) -> Status {
        self.s.lock().unwrap().clone()
    }
}
impl Drop for Engine {
    fn drop(&mut self) {
        self.send(Cmd::Quit);
        let _ = self.done.recv_timeout(D::from_secs(2));
    }
}
fn idle_reply(bytes: &[u8]) -> bool {
    let Some(i) = bytes.windows(4).position(|w| w == [13, 10, 13, 10]) else {
        return false;
    };
    let Ok(v) = serde_json::from_slice::<serde_json::Value>(&bytes[i + 4..]) else {
        return false;
    };
    v["running"] == false && v["voice"]["connected"] == false && v["keys"]["ready"] == false
}
pub fn occupied() -> bool {
    use std::io::{Read, Write};
    let Ok(mut stream) =
        std::net::TcpStream::connect_timeout(&([127, 0, 0, 1], 8787).into(), D::from_millis(150))
    else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(D::from_millis(850)));
    let _ = stream.set_write_timeout(Some(D::from_millis(500)));
    let mut req = b"GET /api/state HTTP/1.0".to_vec();
    req.extend([13, 10]);
    req.extend(b"Host: 127.0.0.1:8787");
    req.extend([13, 10, 13, 10]);
    let mut data = vec![];
    stream.write_all(&req).is_err()
        || stream.take(65536).read_to_end(&mut data).is_err()
        || !idle_reply(&data)
}
fn scan(s: &Shared) {
    let cable = crate::audio::available();
    let list = radio::discover();
    let mut st = s.lock().unwrap();
    st.cable = cable;
    match list {
        Ok(d) => {
            st.devices = d;
            st.note = if occupied() {
                "旧版可能仍在运行 · 请先停止旧版"
            } else {
                "待连接"
            }
            .into()
        }
        Err(e) => st.note = format!("未能读取配对设备：{e}"),
    }
}
fn run(rx: Receiver<Cmd>, s: &Shared) {
    let Ok(_apt) = Apartment::init() else {
        s.lock().unwrap().note = "WinRT 初始化失败".into();
        return;
    };
    scan(s);
    let mut next = rx.recv().unwrap_or(Cmd::Quit);
    loop {
        match next {
            Cmd::Quit => return,
            Cmd::Scan => scan(s),
            Cmd::Stop => {
                let mut st = s.lock().unwrap();
                st.note = "已断开".into();
                st.hid = "已停止".into();
                st.last.clear();
            }
            Cmd::Connect(c) => {
                if let Err(e) = c.validate() {
                    s.lock().unwrap().note = e;
                } else if occupied() {
                    s.lock().unwrap().note = "旧版仍在运行或占用 8787，请先停止".into();
                } else {
                    {
                        let mut st = s.lock().unwrap();
                        st.running = true;
                        st.note = "正在连接…".into();
                        st.hid.clear();
                        st.last.clear();
                        st.key.clear();
                    }
                    let r = session(&c, &rx, s);
                    {
                        let mut st = s.lock().unwrap();
                        st.connected = false;
                        st.talking = false;
                        st.level = 0.;
                        st.battery = None;
                        st.running = false;
                    }
                    match r {
                        Ok(cmd) => {
                            next = cmd;
                            continue;
                        }
                        Err(e) => {
                            let mut st = s.lock().unwrap();
                            st.running = true;
                            st.note = format!("{e} · 5 秒后重试");
                            drop(st);
                            next = match rx.recv_timeout(D::from_secs(5)) {
                                Ok(cmd) => cmd,
                                Err(RecvTimeoutError::Disconnected) => Cmd::Quit,
                                _ => Cmd::Connect(c),
                            };
                            s.lock().unwrap().running = false;
                            continue;
                        }
                    }
                }
            }
        }
        next = rx.recv().unwrap_or(Cmd::Quit);
    }
}
fn caps(v: &[u8]) -> bool {
    v.len() >= 7 && v[..3] == [11, 1, 0] && v[3] & 2 != 0 && u16::from_be_bytes([v[5], v[6]]) == 128
}
fn session(c: &Config, rx: &Receiver<Cmd>, s: &Shared) -> Result<Cmd, String> {
    let (tx, inbox) = mpsc::sync_channel(128);
    let sink = Sink::open()?;
    let link =
        Link::open(addr(&c.address)?, c.hid, tx).map_err(|e| format!("蓝牙连接失败：{e}"))?;
    {
        let mut st = s.lock().unwrap();
        st.hid = link.hid_note.clone();
        st.battery = link.battery;
        st.cable = true;
        st.note = "正在协商 ATVV…".into();
    }
    let mut voice = Held::default();
    let mut decoder = Decoder::default();
    let mut button = Held::default();
    let mut current = 0;
    let mut source = None;
    let mut button_time = Instant::now();
    let mut last_check = Instant::now();
    let opened = last_check;
    let mut started = opened;
    let mut last = opened;
    let mut ready = false;
    let mut active = false;
    let mut release_at = None;
    let mut retry = false;
    loop {
        if let Ok(cmd) = rx.try_recv() {
            return Ok(cmd);
        }
        let now = Instant::now();
        if last_check.elapsed() > D::from_millis(700) {
            last_check = now;
            if !link.alive() {
                return Err("遥控器已离线".into());
            }
            if sink.failed() {
                return Err("虚拟声卡已断开".into());
            }
        }
        if !ready && opened.elapsed() > D::from_secs(7) {
            return Err("遥控器无协议响应，请按键唤醒".into());
        }
        if current != 0 && button_time.elapsed() > D::from_secs(5) {
            button.release();
            current = 0;
        }
        if active && (last.elapsed() > D::from_millis(1500) || started.elapsed() > D::from_secs(90))
        {
            active = false;
            sink.clear();
            release_at = Some(now);
            s.lock().unwrap().key = "录音超时，释放快捷键".into();
        }
        if let Some(t) = release_at {
            if now >= t && (!sink.pending() || now.duration_since(t) > D::from_millis(550)) {
                release_at = None;
                retry = !voice.release();
                let mut st = s.lock().unwrap();
                st.talking = false;
                st.level = 0.;
            }
        }
        if retry {
            retry = !voice.release();
            if retry {
                s.lock().unwrap().key = "松键失败，请切回普通窗口并按一下实体键".into()
            }
        }
        let p = match inbox.recv_timeout(D::from_millis(15)) {
            Ok(p) => p,
            Err(RecvTimeoutError::Timeout) => continue,
            Err(_) => return Err("通知通道关闭".into()),
        };
        let p = match p {
            Packet::Key(k) | Packet::RawKey(k) if c.hid => {
                let src = if matches!(p, Packet::RawKey(_)) {
                    "Raw Input"
                } else {
                    "WinRT HID"
                };
                if BUTTONS.iter().any(|b| b.1 == k) && source.is_none() {
                    source = Some(src);
                    s.lock().unwrap().hid = format!("已收到 {src} 报告");
                }
                if source != Some(src) {
                    continue;
                }
                Packet::Key(k)
            }
            other => other,
        };
        match p {
            Packet::State(v) if v.first() == Some(&11) => {
                if !caps(&v) {
                    return Err("ATVV 格式不支持".into());
                }
                ready = true;
                let mut st = s.lock().unwrap();
                st.connected = true;
                st.note = "已连接".into();
            }
            Packet::State(v) if v.first() == Some(&4) && ready && !active => {
                active = true;
                last = Instant::now();
                decoder = Decoder::default();
                if release_at.take().is_none() {
                    started = last;
                    sink.clear();
                    sink.push(&vec![0.; 48 * c.delay as usize]);
                    let context = crate::hotkey::context();
                    let msg = if c.audio_only {
                        "仅传输音频".into()
                    } else {
                        let r = voice.press(&c.shortcut).unwrap_or_else(|e| e);
                        if c.tap {
                            retry = !voice.release();
                        }
                        r
                    };
                    let mut st = s.lock().unwrap();
                    st.talking = true;
                    st.frames = 0;
                    st.count += 1;
                    st.key = format!("{context} · {msg}");
                }
            }
            Packet::Audio(v) if active && v.len() == 128 => {
                last = Instant::now();
                let (pcm, level) = decoder.decode(&v, c.gain, c.agc);
                sink.push(&pcm);
                let mut st = s.lock().unwrap();
                st.level = level;
                st.frames += 1;
            }
            Packet::State(v) if matches!(v.first(), Some(0 | 12)) && active => {
                active = false;
                release_at = Some(Instant::now() + D::from_millis(120));
            }
            Packet::Key(k) if c.hid && current != k => {
                button.release();
                current = k;
                button_time = Instant::now();
                if let Some(i) = BUTTONS.iter().position(|b| b.1 == k) {
                    let msg = if c.maps[i].is_empty() {
                        "已收到，未映射".into()
                    } else {
                        button.press(&c.maps[i]).unwrap_or_else(|e| e)
                    };
                    let mut st = s.lock().unwrap();

                    st.last = format!("{} · {msg}", BUTTONS[i].0);
                }
            }
            _ => (),
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn lock_check() {
        assert!(!idle_reply(&[]));
        let mut b = vec![13, 10, 13, 10];
        b.extend(br#"{"running":false,"voice":{"connected":false},"keys":{"ready":false}}"#);
        assert!(idle_reply(&b));
    }
    #[test]
    fn format_check() {
        assert!(caps(&[11, 1, 0, 2, 3, 0, 128, 0, 0]));
        assert!(!caps(&[11, 1]));
        assert!(!caps(&[11, 1, 0, 2, 3, 128, 0]));
    }
}
