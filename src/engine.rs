use crate::{
    audio::{Decoder, Sink},
    config::{addr, Config},
    hotkey::Held,
    radio::{self, Apartment, Link, Packet, BUTTONS},
    sayhand_ptt::{Mode, Pending, Ticket},
};
use std::{
    sync::{
        mpsc::{self, Receiver, RecvTimeoutError, Sender},
        Arc, Mutex,
    },
    thread,
    time::{Duration as D, Instant},
};
#[derive(Default, Clone, serde::Serialize, serde::Deserialize)]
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
    pub guard: String,
    pub hits: u32,
    pub seen: u16,
    pub home_count: u32,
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
                    let line=format!("connected={} talk={} frames={} sessions={} note={} key={} hid={} last={} guard={} battery={:?} seen={:04x} home_events={}",s.connected,s.talking,s.frames,s.count,s.note,s.key,s.hid,s.last,s.guard,s.battery,s.seen,s.home_count);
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
            Cmd::Connect(mut c) => {
                if let Err(e) = c.validate() {
                    s.lock().unwrap().note = e;
                } else if occupied() {
                    crate::startup::log("connection blocked: client busy");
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
                    let r = session(&mut c, &rx, s);
                    {
                        let mut st = s.lock().unwrap();
                        st.connected = false;
                        st.guard.clear();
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
                            crate::startup::log("connection failed; retry in 5s");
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
fn switch_binding(c: &Config) -> bool {
    c.hold[6] && crate::hotkey::parse(&c.maps[6]).is_ok_and(|v| v == [164, 9])
}
#[derive(Debug, PartialEq)]
enum SwitchEvent {
    Step(bool),
    Resume,
    End,
}
fn switch_event(k: u16) -> SwitchEvent {
    match k {
        0x44 => SwitchEvent::Step(false),
        0x45 => SwitchEvent::Step(true),
        0x223 => SwitchEvent::Resume,
        _ => SwitchEvent::End,
    }
}
#[test]
fn switch_navigation() {
    let mut c = Config::default();
    c.maps[6] = "alt+tab".into();
    assert!(!switch_binding(&c));
    c.hold[6] = true;
    assert!(switch_binding(&c));
    use SwitchEvent::*;
    assert_eq!(
        [0x44, 0x223, 0x45, 0x223, 0].map(switch_event),
        [Step(false), Resume, Step(true), Resume, End]
    );
    assert_eq!(switch_event(0xe9), End);
    c.maps[6] = "CTRL + TAB".into();
    assert!(!switch_binding(&c));
}
fn same_transport(current: &Config, next: &Config) -> bool {
    current.address == next.address && current.hid == next.hid && current.output == next.output
}
#[test]
fn settings_do_not_reconnect_transport() {
    let c = Config::default();
    let mut next = c.clone();
    next.maps[4] = "SPACE".into();
    next.gain = 1.5;
    next.shortcut = "F8".into();
    assert!(same_transport(&c, &next));
    next.hid = !c.hid;
    assert!(!same_transport(&c, &next));
    next.hid = c.hid;
    next.output = "other".into();
    assert!(!same_transport(&c, &next));
    next.output.clear();
    next.address = "123456789abc".into();
    assert!(!same_transport(&c, &next));
}
fn session(c: &mut Config, rx: &Receiver<Cmd>, s: &Shared) -> Result<Cmd, String> {
    let (tx, inbox) = mpsc::sync_channel(128);
    let sink = Sink::open(&c.output)?;
    let link =
        Link::open(addr(&c.address)?, c.hid, tx).map_err(|e| format!("蓝牙连接失败：{e}"))?;
    {
        let mut st = s.lock().unwrap();
        st.hid = link.hid_note.clone();
        st.battery = link.battery;
        st.cable = crate::audio::available();
        st.note = "正在协商 ATVV…".into();
    }
    let mut voice = Held::default();
    // Declare after Held so abnormal exit cancels the bridge before releasing keys.
    let ptt_mode = Mode::from_env();
    let ptt_enabled = !matches!(&ptt_mode, Mode::Disabled);
    let mut ptt_pending: Option<Pending> = None;
    let mut ptt_ticket: Option<Ticket> = None;
    let mut ptt_audio = Vec::new();
    let mut ptt_blocked = false;
    let mut decoder = Decoder::default();
    let mut held_guard = None;
    let mut button = Held::default();
    let mut current = 0;
    let mut source = None;
    let mut previous = (0, "", Instant::now());
    let mut wheel = None;
    let mut repeat_at = Instant::now();
    let mut guard = crate::hotkey::Guards::default();
    let mut pending: Option<usize> = None;
    let mut switch_enabled = switch_binding(c);
    let mut switching = false;
    let mut queued_steps = std::collections::VecDeque::new();
    // Per-switch counters only: raw reports, WinRT reports, queued and accepted steps.
    let mut right_stats = [0u32; 4];
    let diagnostics = std::env::args().any(|a| a == "--diagnostics");
    let mut trace_remaining = if diagnostics { 80 } else { 0 };
    let mut step_until = None;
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
            match cmd {
                Cmd::Connect(next)
                    if next.validate().is_ok()
                        && same_transport(c, &next)
                        && ready
                        && !active
                        && release_at.is_none()
                        && !retry
                        && current == 0 =>
                {
                    if c.maps != next.maps
                        || c.block_home != next.block_home
                        || c.block_media != next.block_media
                    {
                        guard = crate::hotkey::Guards::default();
                        if next.hid
                            && (link.hid_note.contains("已打开")
                                || link.hid_note.contains("Raw Input 就绪"))
                        {
                            s.lock().unwrap().guard = guard.acquire(&next);
                        }
                    }
                    *c = *next;
                    switch_enabled = switch_binding(c);
                }
                other => return Ok(other),
            }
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
        let homes = guard.drain();
        if homes > 0 {
            let mut st = s.lock().unwrap();
            st.home_count = st.home_count.saturating_add(homes);
        }
        if current != 0 && button_time.elapsed() > D::from_secs(5) {
            right_stats = [0; 4];
            switching = false;
            queued_steps.clear();
            step_until = None;
            button.release();
            current = 0;
            held_guard = None;
            pending = None;
            wheel = None;
            source = None;
        }
        // Let Windows process the unmodified consumer key before pressing modifiers.
        if let Some(i) = pending {
            if c.hold[i] && button_time.elapsed() >= D::from_millis(75) && held_guard.is_some() {
                pending = None;
                let msg = if switching {
                    let result = button.start_switcher();
                    switching = result.is_ok();
                    if !switching {
                        queued_steps.clear();
                    }
                    result
                } else {
                    button.press(&c.maps[i])
                }
                .unwrap_or_else(|e| e);
                s.lock().unwrap().last = format!("{} · {msg}", BUTTONS[i].0);
            }
        }
        if switching && pending.is_none() {
            if step_until.is_some_and(|t| now >= t) && button.finish_step() {
                step_until = None;
            }
            if step_until.is_none() {
                if let Some(right) = queued_steps.pop_front() {
                    let ok = button.switch_step(right);
                    if right && ok {
                        right_stats[3] += 1;
                    }
                    if ok {
                        step_until = Some(now + D::from_millis(36));
                    }
                    s.lock().unwrap().last = format!(
                        "窗口切换 · {}{}",
                        if right { "右" } else { "左" },
                        if ok { "" } else { "发送失败" }
                    );
                }
            }
        }
        if let Some(code) = wheel {
            if now >= repeat_at {
                if !crate::hotkey::wheel(code) {
                    wheel = None;
                }
                repeat_at = now + D::from_millis(85);
            }
        }
        if active && (last.elapsed() > D::from_millis(1500) || started.elapsed() > D::from_secs(90))
        {
            active = false;
            sink.clear();
            if ptt_enabled {
                ptt_pending = None;
                ptt_ticket = None;
                ptt_audio.clear();
                ptt_blocked = true;
            }
            release_at = Some(now);
            s.lock().unwrap().key = "录音超时，释放快捷键".into();
        }
        // Drain queued BLE packets first during the focus handshake. In particular,
        // never dispatch a keydown while an already received release waits in the inbox.
        let queued = if ptt_pending.is_some() {
            match inbox.try_recv() {
                Ok(packet) => Some(packet),
                Err(mpsc::TryRecvError::Empty) => None,
                Err(mpsc::TryRecvError::Disconnected) => return Err("通知通道关闭".into()),
            }
        } else {
            None
        };
        // Poll, rather than block the BLE notification loop, while SayHand gets focus.
        let focus_result = if queued.is_none() {
            ptt_pending.as_ref().and_then(Pending::poll)
        } else {
            None
        };
        if let Some(result) = focus_result {
            ptt_pending = None;
            let accepted = result.ok().and_then(|ticket| {
                if active
                    && !ptt_blocked
                    && !retry
                    && ticket.alive()
                    && crate::hotkey::foreground_is(ticket.hwnd())
                    && voice
                        .press_for_window(&c.shortcut, Some(ticket.hwnd()))
                        .is_ok()
                {
                    return Some(ticket);
                }
                None
            });
            if let Some(ticket) = accepted {
                ptt_ticket = Some(ticket);
                if !sink.push_ptt(&vec![0.; 48 * c.delay as usize]) || !sink.push_ptt(&ptt_audio) {
                    ptt_ticket = None;
                    ptt_blocked = true;
                    sink.clear();
                    retry = !voice.release();
                    s.lock().unwrap().key = "SayHand 音频缓冲不足，本次取消".into();
                } else {
                    s.lock().unwrap().key = "SayHand 已就绪 · 快捷键已按下".into();
                }
            } else {
                ptt_blocked = true;
                // press_for_window may have partially sent the combination.
                retry = !voice.release();
                sink.clear();
                s.lock().unwrap().key = "SayHand 未就绪或焦点已变化，本次取消".into();
            }
            ptt_audio.clear();
        }
        if ptt_ticket
            .as_ref()
            .is_some_and(|ticket| !ticket.alive() || !crate::hotkey::foreground_is(ticket.hwnd()))
        {
            ptt_ticket = None; // CANCEL before releasing the IME key.
            ptt_blocked = true;
            sink.clear();
            retry = !voice.release();
            s.lock().unwrap().key = "SayHand 连接或焦点丢失，本次取消".into();
        }
        if let Some(t) = release_at {
            if now >= t
                && (!sink.pending()
                    || now.duration_since(t) > crate::sayhand_ptt::drain_limit(ptt_enabled))
            {
                release_at = None;
                let drained = !sink.pending();
                // If the bounded drain limit expires, abort rather than submit truncated speech.
                if ptt_ticket.is_some() && (!drained || sink.failed() || !link.alive()) {
                    ptt_ticket = None;
                    sink.clear();
                    s.lock().unwrap().key = "SayHand 音频尚未排空或设备断开，本次取消".into();
                }
                retry = !voice.release();
                if let Some(ticket) = ptt_ticket.take() {
                    let focused = crate::hotkey::foreground_is(ticket.hwnd());
                    let delivered = ticket.finish(!retry && !ptt_blocked, focused, drained);
                    s.lock().unwrap().key = if delivered {
                        "SayHand 已发送松键通知".into()
                    } else {
                        "SayHand 松键通知失败，本次取消".into()
                    };
                }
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
        let p = if let Some(packet) = queued {
            packet
        } else {
            match inbox.recv_timeout(D::from_millis(15)) {
                Ok(p) => p,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err("通知通道关闭".into()),
            }
        };
        let p = match p {
            Packet::Key(k) | Packet::RawKey(k) if c.hid => {
                let k = c.usage(k);
                if switching && k == 0x45 {
                    right_stats[usize::from(matches!(p, Packet::Key(_)))] += 1;
                }
                let src = if matches!(p, Packet::RawKey(_)) {
                    "Raw Input"
                } else {
                    "WinRT HID"
                };
                // Bounded remote-only diagnostics before source selection and de-duplication.
                if switch_enabled
                    && trace_remaining > 0
                    && (matches!(k, 0x223 | 0x44 | 0x45 | 0) || switching)
                {
                    trace_remaining -= 1;
                    crate::startup::log(&format!(
                        "nav +{}ms {src} usage={k:04x} prior={current:04x} switching={switching}",
                        opened.elapsed().as_millis()
                    ));
                }
                if k != 0 && !BUTTONS.iter().any(|b| b.1 == k) {
                    s.lock().unwrap().last = format!("未映射的设备码 0x{k:04X} · {src}");
                    continue;
                }
                if k != 0 && source.is_none() {
                    if previous.0 == k
                        && previous.1 != src
                        && previous.2.elapsed() < D::from_millis(55)
                    {
                        continue;
                    }
                    previous = (k, src, Instant::now());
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
                if !ready
                    && c.hid
                    && (link.hid_note.contains("已打开")
                        || link.hid_note.contains("Raw Input 就绪"))
                {
                    let status = guard.acquire(c);
                    s.lock().unwrap().guard = status;
                }
                ready = true;
                let mut st = s.lock().unwrap();
                st.connected = true;
                crate::startup::log("connected");
                st.note = "已连接".into();
            }
            Packet::State(v) if v.first() == Some(&4) && ready && !active => {
                // A failed/expired physical hold never retries until its up event.
                if ptt_enabled && ptt_blocked {
                    continue;
                }
                active = true;
                last = Instant::now();
                decoder = Decoder::default();
                let tail = release_at.take().is_some();
                if !tail || (ptt_enabled && ptt_ticket.is_none()) {
                    started = last;
                    sink.clear();
                    let msg = if ptt_enabled {
                        ptt_audio.clear();
                        ptt_pending = match &ptt_mode {
                            Mode::Enabled(config) if !c.audio_only && !c.tap && !retry => {
                                Pending::start(config).ok()
                            }
                            _ => None,
                        };
                        ptt_blocked = ptt_pending.is_none();
                        if ptt_blocked {
                            "SayHand 联动不可用或模式不兼容，本次取消".into()
                        } else {
                            "等待 SayHand 确认焦点…".into()
                        }
                    } else {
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
                        format!("{context} · {msg}")
                    };
                    let mut st = s.lock().unwrap();
                    st.talking = true;
                    st.frames = 0;
                    st.count += 1;
                    st.key = msg;
                }
            }
            Packet::Audio(v) if active && v.len() == 128 => {
                last = Instant::now();
                let (pcm, level) = decoder.decode(&v, c.gain, c.agc);
                if !ptt_enabled {
                    sink.push(&pcm);
                } else if ptt_pending.is_some() {
                    if ptt_audio.len() + pcm.len() <= 72000 {
                        ptt_audio.extend_from_slice(&pcm);
                    } else {
                        ptt_pending = None;
                        ptt_audio.clear();
                        ptt_blocked = true;
                        s.lock().unwrap().key = "SayHand 等待过久，本次取消".into();
                    }
                } else if ptt_ticket.is_some() && !sink.push_ptt(&pcm) {
                    ptt_ticket = None;
                    ptt_blocked = true;
                    sink.clear();
                    retry = !voice.release();
                    s.lock().unwrap().key = "SayHand 音频缓冲不足，本次取消".into();
                }
                let mut st = s.lock().unwrap();
                st.level = if ptt_enabled && ptt_blocked {
                    0.
                } else {
                    level
                };
                st.frames += 1;
            }
            Packet::State(v)
                if matches!(v.first(), Some(0 | 12))
                    && (active || (ptt_enabled && ptt_blocked)) =>
            {
                if ptt_enabled {
                    // A release during handshake must not create an IME keydown later.
                    if ptt_pending.take().is_some() {
                        ptt_audio.clear();
                        sink.clear();
                        s.lock().unwrap().key = "SayHand 尚未就绪就松键，本次取消".into();
                    }
                    ptt_blocked = false;
                }
                active = false;
                release_at = Some(Instant::now() + D::from_millis(120));
            }
            Packet::Key(k) if c.hid && current != k => {
                if switching {
                    match switch_event(k) {
                        SwitchEvent::Step(right) => {
                            current = k;
                            if pending.is_none() {
                                button_time = Instant::now();
                            }
                            let ok = queued_steps.len() < 16;
                            if ok {
                                queued_steps.push_back(right);
                                if right {
                                    right_stats[2] += 1;
                                }
                            }
                            let i = if right { 3 } else { 2 };
                            let mut st = s.lock().unwrap();
                            st.seen |= 1 << i;
                            st.hits = st.hits.saturating_add(1);
                            st.last = format!(
                                "窗口切换 · {}{}",
                                BUTTONS[i].0,
                                if ok { "" } else { "失败" }
                            );
                            continue;
                        }
                        SwitchEvent::Resume => {
                            current = k;
                            continue;
                        }
                        SwitchEvent::End => {
                            switching = false;
                            queued_steps.clear();
                            step_until = None;
                        }
                    }
                }
                button.release();
                held_guard = None;
                if switch_enabled
                    && matches!(current, 0x223 | 0x44 | 0x45)
                    && (current == 0x223 || right_stats != [0; 4])
                {
                    let [raw, hid, queued, sent] = right_stats;
                    if diagnostics {
                        crate::startup::log(&format!(
                            "switch right raw={raw} hid={hid} queued={queued} accepted={sent}"
                        ));
                    }
                    right_stats = [0; 4];
                }
                if let Some(i) = pending.take() {
                    if k == 0 {
                        let mut msg = button.press(&c.maps[i]).unwrap_or_else(|e| e);
                        if !button.release() {
                            msg = "松键失败".into();
                        }
                        s.lock().unwrap().last = format!("{} · {msg}", BUTTONS[i].0);
                    }
                }
                wheel = None;
                current = k;
                if k == 0 {
                    source = None;
                }
                button_time = Instant::now();
                if let Some(i) = BUTTONS.iter().position(|b| b.1 == k) {
                    let msg = if guard.covers(k)
                        && crate::hotkey::wheel_code(&c.maps[i]).is_none()
                        && crate::hotkey::mouse_button(&c.maps[i]).is_none()
                    {
                        pending = Some(i);
                        if c.hold[i] {
                            held_guard = guard.hold(k, &c.maps[i]);
                        }
                        switching = i == 6 && switch_enabled && held_guard.is_some();
                        if held_guard.is_some() {
                            "准备按住".into()
                        } else {
                            "松开后执行".into()
                        }
                    } else if i == 6 && switch_enabled {
                        let result = button.start_switcher();
                        switching = result.is_ok();
                        result.unwrap_or_else(|e| e)
                    } else if let Some(code) = crate::hotkey::wheel_code(&c.maps[i]) {
                        if crate::hotkey::wheel(code) {
                            if c.hold[i] {
                                wheel = Some(code);
                            }
                            repeat_at = Instant::now() + D::from_millis(350);
                            "已滚动".into()
                        } else {
                            "Windows 未接受滚轮".into()
                        }
                    } else if c.maps[i].trim().is_empty() {
                        "已收到，未映射".into()
                    } else {
                        let result = button.press_mapping(&c.maps[i]);
                        if !c.hold[i] && !button.release() {
                            "松键失败".into()
                        } else {
                            result.unwrap_or_else(|e| e)
                        }
                    };
                    let mut st = s.lock().unwrap();

                    st.seen |= 1u16 << i;
                    st.hits = st.hits.saturating_add(1);
                    st.last = format!("#{}   {} · {msg}", st.hits, BUTTONS[i].0);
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
