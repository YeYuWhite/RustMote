use crate::{
    config::Config,
    engine::{Cmd, Engine, Status},
    radio::BUTTONS,
};
use eframe::egui::*;
include!("view.rs");
use std::{
    sync::mpsc::{channel, Receiver, Sender},
    time::Duration,
};
use tray_icon::{
    menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
    TrayIcon, TrayIconBuilder, TrayIconEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;
const PAGES: [&str; 5] = ["概览", "语音与音频", "按键映射", "设备与诊断", "外观"];
const ACCENTS: [(u32, &str); 7] = [
    (0x007aff, "蓝色"),
    (0x6155d9, "靛蓝"),
    (0xa34bce, "紫色"),
    (0xe33366, "玫红"),
    (0xe87616, "橙色"),
    (0x179463, "绿色"),
    (0x64748b, "石墨"),
];
fn rgb(v: u32) -> Color32 {
    Color32::from_rgb((v >> 16) as u8, (v >> 8) as u8, v as u8)
}
fn tone(ui: &Ui, light: u32, dark: u32) -> Color32 {
    rgb(if ui.visuals().dark_mode { dark } else { light })
}
fn accent(ui: &Ui) -> Color32 {
    ui.visuals().selection.bg_fill
}
pub fn icon() -> Vec<u8> {
    let mut a = vec![];
    for y in 0i32..64 {
        for x in 0i32..64 {
            let d = (x - 32).abs();
            let t = (y - 32).abs();
            let h = [8, 17, 11, 22, 12, 16, 7];
            let k = x / 8;
            let b = if (d - 17).max(0).pow(2) + (t - 17).max(0).pow(2) > 210 {
                [0, 0, 0, 0]
            } else if k > 0 && k < 8 && (x % 8 - 4).abs() <= 2 && t < h[(k - 1) as usize] {
                [255; 4]
            } else {
                [14, 150 - y as u8, 248, 255]
            };
            a.extend(b);
        }
    }
    a
}
fn window() -> windows_sys::Win32::Foundation::HWND {
    unsafe { FindWindowW(windows_sys::w!("Window Class"), windows_sys::w!("RustMote")) }
}
pub fn restore() {
    unsafe {
        let w = window();
        if !w.is_null() {
            ShowWindow(w, SW_RESTORE);
            SetForegroundWindow(w);
        }
    }
}
fn tray(ctx: &Context, tx: Sender<String>) -> Result<TrayIcon, Box<dyn std::error::Error>> {
    let m = Menu::new();
    for (id, label) in [
        ("show", "打开 RustMote"),
        ("start", "连接遥控器"),
        ("stop", "断开连接"),
        ("quit", "退出 RustMote"),
    ] {
        if id == "quit" {
            m.append(&PredefinedMenuItem::separator())?;
        }
        m.append(&MenuItem::with_id(id, label, true, None))?;
    }
    let tray = TrayIconBuilder::new()
        .with_tooltip("RustMote · 无线遥控麦")
        .with_icon(tray_icon::Icon::from_rgba(icon(), 64, 64)?)
        .with_menu(Box::new(m))
        .with_menu_on_left_click(false)
        .build()?;
    TrayIconEvent::set_event_handler(Some(|ev| {
        if matches!(ev, TrayIconEvent::DoubleClick { .. }) {
            restore()
        }
    }));
    let cx = ctx.clone();
    MenuEvent::set_event_handler(Some(move |e: MenuEvent| {
        if matches!(e.id.0.as_str(), "show" | "quit") {
            restore()
        }
        let _ = tx.send(e.id.0);
        cx.request_repaint();
    }));
    Ok(tray)
}
fn font(ctx: &Context) {
    let mut f = FontDefinitions::default();
    if let Ok(bytes) = std::fs::read("C:/Windows/Fonts/msyh.ttc") {
        f.font_data
            .insert("yahei".into(), FontData::from_owned(bytes).into());
        for family in [FontFamily::Proportional, FontFamily::Monospace] {
            f.families
                .entry(family)
                .or_default()
                .insert(0, "yahei".into());
        }
        ctx.set_fonts(f);
    }
}
fn style(ctx: &Context, c: &Config) {
    ctx.set_theme(match c.theme {
        1 => ThemePreference::Light,
        2 => ThemePreference::Dark,
        _ => ThemePreference::System,
    });
    let tint = rgb(ACCENTS.get(c.accent as usize).unwrap_or(&ACCENTS[0]).0);
    for dark in [false, true] {
        let pick = |a, b| rgb(if dark { b } else { a });
        let mut st = Style {
            visuals: if dark {
                Visuals::dark()
            } else {
                Visuals::light()
            },
            ..Default::default()
        };
        let v = &mut st.visuals;
        v.override_text_color = Some(pick(0x1d1d1f, 0xf5f5f7));
        v.selection.bg_fill = tint;
        v.selection.stroke = Stroke::new(1_f32, Color32::WHITE);
        v.hyperlink_color = tint;
        v.panel_fill = pick(0xf5f5f7, 0x1c1c1e);
        v.extreme_bg_color = pick(0xf0f1f5, 0x202023);
        v.widgets.inactive.weak_bg_fill = pick(0xededf1, 0x414145);
        v.widgets.inactive.bg_fill = pick(0xe9e9ee, 0x444448);
        v.widgets.hovered.weak_bg_fill = pick(0xe0e2e8, 0x505054);
        v.widgets.active.weak_bg_fill = tint.gamma_multiply(0.7);
        for w in [
            &mut v.widgets.inactive,
            &mut v.widgets.hovered,
            &mut v.widgets.active,
        ] {
            w.corner_radius = CornerRadius::same(8);
            w.bg_stroke = Stroke::NONE;
        }
        st.spacing.button_padding = vec2(12., 6.);
        st.spacing.item_spacing = vec2(9., 9.);
        st.spacing.interact_size.y = 30.;
        for t in [TextStyle::Button, TextStyle::Body] {
            st.text_styles.insert(t, FontId::proportional(14.));
        }
        ctx.set_style_of(if dark { Theme::Dark } else { Theme::Light }, st);
    }
}
fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(tone(ui, 0xffffff, 0x2b2b2e))
        .stroke(Stroke::new(1_f32, tone(ui, 0xe5e5e9, 0x38383c)))
        .corner_radius(17)
        .inner_margin(18)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}
fn title(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).size(16.).strong());
}
fn sub(ui: &mut Ui, t: impl Into<String>) {
    ui.label(
        RichText::new(t)
            .color(tone(ui, 0x64646c, 0xaeaeb4))
            .size(13.),
    );
}
fn action(ui: &mut Ui, t: &str) -> bool {
    ui.add(
        Button::new(RichText::new(t).color(Color32::WHITE))
            .fill(accent(ui))
            .corner_radius(18)
            .min_size(vec2(90., 34.)),
    )
    .clicked()
}
fn device_art(p: &Painter, o: Pos2, tint: Color32) {
    let at = |x: f32, y: f32| o + vec2(x * 0.973 - y * 0.23, y * 0.973 + x * 0.23);
    let line = |x: f32, y: f32, w: f32, col: Color32| {
        let a = at(x, y - 62.);
        let b = at(x, y + 62.);
        p.line_segment([a, b], Stroke::new(w, col));
        for pt in [a, b] {
            p.circle_filled(pt, w / 2., col);
        }
    };
    for i in (0..10).rev() {
        line(4., 8., 65. + i as f32 * 2., Color32::from_black_alpha(4));
    }
    line(0., 2., 65., rgb(0xbabdc2));
    line(0., 0., 65., rgb(0xe5e6e9));
    line(-1., -1., 62., rgb(0xf9fafa));
    let pad = at(0., -60.);
    p.circle_filled(pad, 28., rgb(0xcfd2d6));
    p.circle_filled(pad - vec2(0., 1.), 27.5, rgb(0xe7e8eb));
    p.circle_stroke(pad, 16., Stroke::new(1_f32, rgb(0xc4c6ca)));
    p.circle_filled(pad, 15.5, rgb(0xf9fafb));
    for (i, s) in ["‹", "", "", "–", "+", "•", "▶", "N", "○", ""]
        .iter()
        .enumerate()
    {
        let pos = at(
            if i % 2 == 0 { -13. } else { 13. },
            -16. + i32::try_from(i / 2).unwrap() as f32 * 23.,
        );
        p.circle_filled(pos + vec2(0., 1.), 9.7, rgb(0xd0d1d4));
        p.circle_filled(pos, 9.5, if i == 1 { tint } else { rgb(0xeaebee) });
        if i == 2 {
            let a = rgb(0x74767c);
            p.add(Shape::line(
                vec![pos + vec2(-4., 0.), pos + vec2(0., -4.), pos + vec2(4., 0.)],
                Stroke::new(1.2_f32, a),
            ));
            p.rect_stroke(
                Rect::from_center_size(pos + vec2(0., 1.5), vec2(6., 5.)),
                1,
                Stroke::new(1_f32, a),
                StrokeKind::Inside,
            );
        } else if i == 9 {
            p.rect_stroke(
                Rect::from_center_size(pos, vec2(9., 6.)),
                1,
                Stroke::new(1_f32, rgb(0x74767c)),
                StrokeKind::Inside,
            );
        } else if i == 1 {
            for j in -1i32..=1 {
                p.rect_filled(
                    Rect::from_center_size(
                        pos + vec2(j as f32 * 3., 0.),
                        vec2(1.7, 10. - j.abs() as f32 * 5.),
                    ),
                    1,
                    Color32::WHITE,
                );
            }
        } else {
            p.text(
                pos,
                Align2::CENTER_CENTER,
                *s,
                FontId::proportional(if i == 0 { 16. } else { 10. }),
                if i == 7 || i == 6 {
                    rgb(0xdb252a)
                } else {
                    rgb(0x74767c)
                },
            );
        }
    }
}
fn chord(key: Key, mut mods: String, m: Modifiers) -> String {
    for (held, name) in [(m.ctrl, "CTRL"), (m.alt, "ALT"), (m.shift, "SHIFT")] {
        if held && !mods.contains(name) {
            if !mods.is_empty() {
                mods.push_str(" + ")
            }
            mods.push_str(name)
        }
    }
    let name = format!("{key:?}").to_ascii_uppercase();
    let name = name
        .strip_prefix("ARROW")
        .or_else(|| name.strip_prefix("NUM"))
        .unwrap_or(&name);
    if mods.is_empty() {
        name.into()
    } else {
        format!("{mods} + {name}")
    }
}
#[test]
fn capture_combinations() {
    for (key, mods, want) in [
        (Key::ArrowLeft, "RCTRL", "RCTRL + LEFT"),
        (Key::Num1, "LWIN", "LWIN + 1"),
        (Key::F12, "", "F12"),
        (Key::Tab, "ALT", "ALT + TAB"),
    ] {
        let v = chord(key, mods.into(), Modifiers::default());
        assert_eq!(v, want);
        assert!(crate::hotkey::parse(&v).is_ok());
    }
}
fn take_binding(input: &mut RawInput, cancel: Rect, held: &str) -> Option<String> {
    let mut result = None;
    input.events.retain(|e| {
        let value = match e {
            Event::Key {
                key: Key::Escape,
                pressed: true,
                ..
            } => String::new(),
            Event::Key {
                key,
                pressed: true,
                repeat: false,
                modifiers,
                ..
            } => chord(*key, held.into(), *modifiers),
            Event::Copy => chord(Key::C, held.into(), Modifiers::CTRL),
            Event::Cut => chord(Key::X, held.into(), Modifiers::CTRL),
            Event::Paste(_) => chord(Key::V, held.into(), Modifiers::CTRL),
            Event::MouseWheel { delta, .. } if delta.y != 0. => if delta.y > 0. {
                "WHEEL_UP"
            } else {
                "WHEEL_DOWN"
            }
            .into(),
            Event::PointerButton {
                pos,
                button,
                pressed: true,
                ..
            } if !cancel.contains(*pos) => match button {
                PointerButton::Primary => "MOUSE_LEFT",
                PointerButton::Secondary => "MOUSE_RIGHT",
                PointerButton::Middle => "MOUSE_MIDDLE",
                _ => return false,
            }
            .into(),
            Event::Text(_) | Event::Key { pressed: true, .. } | Event::MouseWheel { .. } => {
                return false
            }
            _ => return true,
        };
        result.get_or_insert(value);
        false
    });
    result
}
#[test]
fn capture_win_and_ctrl() {
    let mut input = RawInput::default();
    input.events.push(Event::Key {
        key: Key::L,
        physical_key: Some(Key::L),
        pressed: true,
        repeat: false,
        modifiers: Modifiers::CTRL,
    });
    assert_eq!(
        take_binding(&mut input, Rect::NOTHING, "LWIN").as_deref(),
        Some("LWIN + CTRL + L")
    );
    assert!(input.events.is_empty());
    input.events.push(Event::Copy);
    assert_eq!(
        take_binding(&mut input, Rect::NOTHING, "RCTRL").as_deref(),
        Some("RCTRL + C")
    );
}
#[test]
fn mouse_capture() {
    let mut input = RawInput::default();
    let cancel = Rect::from_min_size(Pos2::ZERO, vec2(20., 20.));
    for (button, name) in [
        (PointerButton::Primary, "MOUSE_LEFT"),
        (PointerButton::Secondary, "MOUSE_RIGHT"),
        (PointerButton::Middle, "MOUSE_MIDDLE"),
    ] {
        let click = |pos| Event::PointerButton {
            pos,
            button,
            pressed: true,
            modifiers: Modifiers::default(),
        };
        input.events = vec![click(Pos2::ZERO)];
        assert_eq!(take_binding(&mut input, cancel, ""), None);
        assert_eq!(input.events.len(), 1);
        input.events = vec![click(pos2(40., 40.))];
        assert_eq!(take_binding(&mut input, cancel, "").as_deref(), Some(name));
        assert!(input.events.is_empty());
    }
    for (y, key) in [(1., "WHEEL_UP"), (-1., "WHEEL_DOWN")] {
        input.events = vec![Event::MouseWheel {
            unit: MouseWheelUnit::Line,
            delta: vec2(0., y),
            phase: TouchPhase::Move,
            modifiers: Modifiers::default(),
        }];
        assert_eq!(take_binding(&mut input, cancel, "").as_deref(), Some(key));
        assert!(input.events.is_empty());
    }
}
#[derive(Default)]
struct AudioPanel {
    outputs: Option<Vec<String>>,
    mic: bool,
    meter: Option<crate::audio::Meter>,
    level: f32,
    request: Option<Receiver<Result<String, String>>>,
    message: String,
}
impl AudioPanel {
    fn show(&mut self, ui: &mut Ui, output: &mut String, saved: &str) {
        use crate::{audio, endpoints};
        ui.horizontal(|ui| {
            title(ui, "音频设备");
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.small_button("刷新").clicked() {
                    self.outputs = None;
                    self.meter = None;
                    self.message.clear();
                }
            });
        });
        if self.outputs.is_none() {
            self.outputs = Some(audio::outputs());
            self.mic = audio::mic_available();
        }
        let list = self.outputs.as_deref().unwrap_or_default();
        let cable = list.iter().any(|name| audio::cable(name));
        ui.horizontal(|ui| {
            ui.label("音频输出");
            ComboBox::from_id_salt("output-endpoint")
                .width((ui.available_width() - 10.).min(385.))
                .truncate()
                .selected_text(if output.is_empty() {
                    "自动 · VB-CABLE"
                } else {
                    output.as_str()
                })
                .show_ui(ui, |ui| {
                    ui.selectable_value(output, String::new(), "自动 · VB-CABLE");
                    for name in list {
                        ui.selectable_value(output, name.clone(), name);
                    }
                });
        });
        let routed = output.is_empty() || audio::cable(output);
        if !routed {
            sub(
                ui,
                "将直接播放遥控器声音，不会传入 VB-CABLE。请注意扬声器回声。",
            );
        }
        if output != saved {
            sub(ui, "保存并重连后更换输出设备。");
        }
        ui.horizontal_wrapped(|ui| {
            ui.label("虚拟麦克风");
            sub(
                ui,
                if self.mic {
                    "CABLE Output · 可用"
                } else {
                    "CABLE Output · 不可用"
                },
            );
            if self.mic && cable {
                sub(ui, "VB-CABLE 已就绪");
            } else {
                ui.hyperlink_to("VB-CABLE 官方下载", "https://vb-audio.com/Cable/");
            }
        });
        if !cable && self.mic {
            sub(ui, "请检查 CABLE Input 是否启用并支持双声道 48 kHz。");
        }
        if let Some(rx) = &self.request {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            match rx.try_recv() {
                Ok(r) => {
                    self.message = r.unwrap_or_else(|e| e);
                    self.request = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    self.request = None;
                    self.message = "系统音频接口不可用".into();
                }
                _ => {}
            }
        }
        ui.horizontal_wrapped(|ui| {
            for (restore, label) in [(false, "设为系统默认麦克风"), (true, "恢复原麦克风")]
            {
                let enabled = if restore {
                    endpoints::can_restore()
                } else {
                    self.mic
                };
                if ui
                    .add_enabled(enabled && self.request.is_none(), Button::new(label))
                    .on_hover_text("修改系统默认录音设备，其他跟随系统的应用也会受影响")
                    .on_disabled_hover_text(if restore {
                        "还没有通过 RustMote 保存过原麦克风"
                    } else {
                        "请先检查虚拟麦克风"
                    })
                    .clicked()
                {
                    let (tx, rx) = channel();
                    self.request = Some(rx);
                    self.message = "正在切换…".into();
                    std::thread::spawn(move || {
                        let _ = tx.send(endpoints::change(restore));
                    });
                }
            }
            if ui
                .add_enabled(
                    self.mic && routed && output == saved,
                    Button::new(if self.meter.is_some() {
                        "停止测试"
                    } else {
                        "麦克风测试"
                    }),
                )
                .on_hover_text("读取 CABLE Output 的实际电平，15 秒后停止")
                .clicked()
                && self.meter.take().is_none()
            {
                self.level = 0.;
                self.message.clear();
                match audio::Meter::start() {
                    Ok(m) => self.meter = Some(m),
                    Err(e) => self.message = e,
                }
            }
        });
        if let Some(m) = &self.meter {
            if m.failed()
                || m.started.elapsed() >= Duration::from_secs(15)
                || !routed
                || output != saved
            {
                if m.failed() {
                    self.message = "录音设备已断开".into();
                }
                self.meter = None;
            } else {
                ui.ctx().request_repaint_after(Duration::from_millis(50));
                self.level = m.level().max(self.level * 0.86);
                ui.add(
                    ProgressBar::new(self.level.sqrt()).text("按住遥控器语音键说话 · CABLE Output"),
                );
            }
        }
        if !self.message.is_empty() {
            sub(ui, &self.message);
        }
    }
}
pub struct App {
    audio_panel: AudioPanel,
    learn: Option<(u64, std::time::Instant)>,
    source_note: String,
    held_mods: String,
    capture: Option<(usize, std::time::Instant, Rect)>,
    login: std::io::Result<bool>,
    e: Engine,
    c: Config,
    page: usize,
    tray: Option<TrayIcon>,
    rx: Receiver<String>,
    notice: String,
    history: [f32; 62],
    quit: bool,
    first: bool,
    device_name: String,
    restoring: bool,
    saved: Config,

    start_hidden: bool,
}
impl App {
    fn capture_key(&mut self, ctx: &Context, input: &mut RawInput) {
        let Some((row, start, cancel)) = self.capture else {
            return;
        };
        if self.page != 2
            || !input.focused
            || start.elapsed() >= Duration::from_secs(15)
            || unsafe { GetForegroundWindow() != window() }
        {
            self.capture = None;
            return;
        }
        ctx.request_repaint_after(Duration::from_millis(16));
        let held = crate::hotkey::modifiers();
        if !held.is_empty() && held.split('+').count() >= self.held_mods.split('+').count() {
            self.held_mods = held.clone();
        }
        if start.elapsed() < Duration::from_millis(220) {
            input
                .events
                .retain(|e| !matches!(e, Event::PointerButton { pressed: true, .. }));
        }
        let result = take_binding(
            input,
            cancel,
            if held.is_empty() {
                &self.held_mods
            } else {
                &held
            },
        );
        if result.is_none() && held.is_empty() && !self.held_mods.is_empty() {
            if crate::hotkey::parse(&self.held_mods).is_ok() {
                self.c.maps[row] = self.held_mods.clone();
            }
            self.capture = None;
            return;
        }
        if let Some(value) = result {
            self.capture = None;
            if value.is_empty() {
                return;
            }
            if crate::hotkey::MOUSE.iter().any(|(k, _)| *k == value)
                || crate::hotkey::parse(&value).is_ok()
            {
                self.c.maps[row] = value;
            } else {
                self.notice = "暂不支持这个键".into()
            }
        }
    }
    pub fn new(ctx: &Context) -> Self {
        font(ctx);
        let (tx, rx) = channel();
        let mut notice = String::new();
        let tray = tray(ctx, tx)
            .map_err(|e| notice = format!("托盘不可用：{e}"))
            .ok();
        let mut c = Config::read();
        style(ctx, &c);
        let e = Engine::new();
        let trial = std::env::args().any(|a| a == "--trial");
        if trial {
            c.hid = true;
        }
        if c.auto && !trial {
            if let Err(err) = c.validate() {
                notice = err;
                crate::startup::log("invalid configuration");
            } else {
                crate::startup::log("auto connect requested");
                e.send(Cmd::Connect(Box::new(c.clone())))
            }
        }
        Self {
            login: crate::startup::enabled(),
            audio_panel: AudioPanel::default(),
            learn: None,
            source_note: String::new(),

            held_mods: String::new(),
            capture: None,
            e,
            saved: c.clone(),
            c,
            page: 0,
            tray,
            rx,
            notice,
            history: [0.; 62],
            quit: false,
            first: true,
            device_name: "Chromecast Remote".into(),
            restoring: false,

            start_hidden: std::env::args().any(|a| a == "--tray"),
        }
    }
    fn apply(&mut self, connect: bool) {
        match self.c.save() {
            Ok(()) => {
                self.saved = self.c.clone();
                self.notice = if connect {
                    "正在应用设置…"
                } else {
                    "设置已保存"
                }
                .into();
                if connect {
                    self.e.send(Cmd::Connect(Box::new(self.c.clone())))
                }
            }
            Err(e) => self.notice = e,
        }
    }
    fn dashboard(&mut self, ui: &mut Ui, s: &Status) {
        let tint = accent(ui);
        let ink = ui.visuals().text_color();
        let muted = tone(ui, 0x676772, 0xb0b0b8);
        let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 236.), Sense::hover());
        let p = ui.painter();
        let o = r.left_top();
        p.rect_filled(r, 22, tone(ui, 0xffffff, 0x29292c));
        let art = r.right_center() - vec2(119., 0.);
        for i in (0..54).rev() {
            p.circle_filled(art, 44. + i as f32 * 1.35, tint.gamma_multiply(0.006));
        }
        device_art(p, art, tint);
        let green = tone(ui, 0x11854a, 0x39d779);
        let st = if s.talking {
            "正在收音"
        } else if s.connected {
            "已连接"
        } else if s.running {
            "连接中"
        } else {
            "待连接"
        };
        let color = if s.connected { green } else { muted };
        p.circle_filled(o + vec2(32., 34.), 4.5, color);
        p.text(
            o + vec2(44., 34.),
            Align2::LEFT_CENTER,
            st,
            FontId::proportional(14.),
            color,
        );
        if let Some(b) = s.battery {
            let rect = Rect::from_min_size(o + vec2(128., 27.), vec2(27., 14.));
            p.rect_stroke(rect, 4, Stroke::new(1_f32, muted), StrokeKind::Inside);
            p.rect_filled(
                Rect::from_min_size(rect.min + vec2(2., 2.), vec2(23. * b as f32 / 100., 10.)),
                2,
                if b < 15 { rgb(0xff453a) } else { green },
            );
            p.rect_filled(
                Rect::from_min_size(rect.right_center() + vec2(1., -3.), vec2(2., 6.)),
                1,
                muted,
            );
            p.text(
                o + vec2(164., 34.),
                Align2::LEFT_CENTER,
                format!("{b}%"),
                FontId::proportional(13.),
                muted,
            );
        }
        let name = if self.device_name.chars().count() > 23 {
            self.device_name.chars().take(21).collect::<String>() + "…"
        } else {
            self.device_name.clone()
        };
        p.text(
            o + vec2(26., 87.),
            Align2::LEFT_CENTER,
            name,
            FontId::proportional(if r.width() < 555. { 23. } else { 28. }),
            ink,
        );
        p.text(
            o + vec2(28., 127.),
            Align2::LEFT_CENTER,
            if s.connected {
                "按住遥控器语音键说话，松开结束。"
            } else {
                "选择已配对的蓝牙遥控器。"
            },
            FontId::proportional(14.),
            muted,
        );
        let b = Rect::from_min_size(o + vec2(26., 171.), vec2(116., 36.));
        if ui
            .put(
                b,
                Button::new(
                    RichText::new(if s.running {
                        "断开连接"
                    } else {
                        "连接遥控器"
                    })
                    .color(Color32::WHITE),
                )
                .corner_radius(18)
                .fill(tint),
            )
            .clicked()
        {
            if s.running {
                self.e.send(Cmd::Stop);
                self.notice.clear()
            } else {
                self.apply(true)
            }
        }
        if ui
            .put(
                b.translate(vec2(125., 0.)),
                Button::new("设备详情  ›").frame(false),
            )
            .clicked()
        {
            self.page = 3;
        }
        ui.add_space((r.bottom() + 12. - ui.cursor().min.y).max(0.));
        if !s.connected && !s.note.is_empty() {
            sub(ui, &s.note)
        }
        card(ui, |ui| {
            ui.horizontal(|ui| {
                title(ui, "麦克风");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    sub(
                        ui,
                        if !self.saved.output.is_empty() && !crate::audio::cable(&self.saved.output)
                        {
                            "自选输出 · 48 kHz"
                        } else if s.cable {
                            "VB-CABLE   ·   48 kHz"
                        } else {
                            "未找到 VB-CABLE"
                        },
                    )
                });
            });
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 48.), Sense::hover());
            for (i, &a) in self.history.iter().enumerate() {
                let dx = r.width() / 62.;
                let h = if s.talking { 4. + a.sqrt() * 39. } else { 4. };
                ui.painter().rect_filled(
                    Rect::from_center_size(
                        pos2(r.left() + dx * (i as f32 + 0.5), r.center().y),
                        vec2(4., h),
                    ),
                    2,
                    if s.talking {
                        tint
                    } else {
                        tone(ui, 0xcacbd3, 0x56565e)
                    },
                );
            }
            sub(
                ui,
                format!(
                    "本次运行   {} 次收音     ·     最近 {:.2} 秒",
                    s.count,
                    s.frames as f32 * 0.016
                ),
            );
        });
        card(ui, |ui| {
            for (i, label, val) in [
                (
                    1,
                    "语音快捷键",
                    if self.saved.audio_only {
                        "仅传输音频".into()
                    } else {
                        self.saved.shortcut.clone()
                    },
                ),
                (
                    2,
                    "遥控器按键",
                    format!(
                        "{} 项映射",
                        self.saved.maps.iter().filter(|v| !v.is_empty()).count()
                    ),
                ),
            ] {
                let (r, res) =
                    ui.allocate_exact_size(vec2(ui.available_width(), 29.), Sense::click());
                if res.clicked() {
                    self.page = i
                }
                let p = ui.painter();
                p.text(
                    r.left_center(),
                    Align2::LEFT_CENTER,
                    label,
                    FontId::proportional(15.),
                    ink,
                );
                p.text(
                    r.right_center(),
                    Align2::RIGHT_CENTER,
                    format!("{val}    ›"),
                    FontId::proportional(14.),
                    muted,
                );
                if i == 1 {
                    ui.separator();
                }
            }
        });
    }
    fn sound(&mut self, ui: &mut Ui) {
        card(ui, |ui| {
            title(ui, "语音快捷键");
            ui.horizontal(|ui| {
                ui.selectable_value(&mut self.c.tap, false, "按住说话");
                ui.selectable_value(&mut self.c.tap, true, "点按一次");
                ui.checkbox(&mut self.c.audio_only, "仅音频");
            });
            ui.add_enabled(
                !self.c.audio_only,
                TextEdit::singleline(&mut self.c.shortcut)
                    .desired_width(260.)
                    .hint_text("与输入法快捷键保持一致"),
            );
        });
        card(ui, |ui| {
            self.audio_panel
                .show(ui, &mut self.c.output, &self.saved.output)
        });
        card(ui, |ui| {
            title(ui, "音频处理");
            ui.checkbox(&mut self.c.agc, "自动增益");
            ui.add(
                Slider::new(&mut self.c.gain, 0.25..=10.)
                    .text("增益")
                    .suffix(" ×")
                    .fixed_decimals(2),
            );
            ui.add(
                Slider::new(&mut self.c.delay, 0..=600)
                    .text("开麦预留")
                    .suffix(" ms"),
            );
        });
        card(ui, |ui| {
            match &self.login {
                Ok(on) => {
                    let mut checked = *on;
                    if ui
                        .checkbox(&mut checked, "登录 Windows 后启动到托盘（立即生效）")
                        .on_hover_text("仅对当前用户生效，不需要管理员权限")
                        .changed()
                    {
                        match crate::startup::set(checked) {
                            Ok(v) => self.login = Ok(v),
                            Err(e) => self.notice = format!("启动项设置失败：{e}"),
                        }
                    }
                }
                Err(e) => {
                    ui.label(format!("无法读取启动项：{e}"));
                }
            }
            ui.checkbox(&mut self.c.auto, "打开 RustMote 后自动连接");
            sub(ui, "关闭或最小化窗口会收起到系统托盘，双击图标恢复。");
        });
    }
    fn appearance(&mut self, ui: &mut Ui) {
        let before = (self.c.theme, self.c.accent);
        card(ui, |ui| {
            title(ui, "显示模式");
            ui.horizontal(|ui| {
                let width = ((ui.available_width() - 22.) / 3.).floor();
                for (i, name) in ["跟随系统", "浅色", "深色"].iter().enumerate() {
                    let (r, resp) = ui.allocate_exact_size(vec2(width, 120.), Sense::click());
                    if resp.clicked() {
                        self.c.theme = i as u8;
                    }
                    let p = ui.painter();
                    let b = r.shrink2(vec2(7., 20.)).translate(vec2(0., -13.));
                    p.rect_filled(b, 10, if i == 2 { rgb(0x282932) } else { rgb(0xeceef4) });
                    if i == 0 {
                        let mut right = b;
                        right.min.x = b.center().x;
                        p.rect_filled(
                            right,
                            CornerRadius {
                                nw: 0,
                                ne: 10,
                                sw: 0,
                                se: 10,
                            },
                            rgb(0x282932),
                        );
                    }
                    p.rect_filled(
                        Rect::from_min_size(b.min + vec2(8., 12.), vec2(width * 0.25, 10.)),
                        4,
                        accent(ui),
                    );
                    for j in 0..3 {
                        p.rect_filled(
                            Rect::from_min_size(
                                b.min + vec2(width * 0.39, 12. + j as f32 * 19.),
                                vec2(width * 0.42, 12.),
                            ),
                            4,
                            if i == 1 {
                                Color32::WHITE
                            } else {
                                rgb(0x535460)
                            },
                        );
                    }
                    p.rect_stroke(
                        b.expand(2.),
                        12,
                        Stroke::new(
                            2_f32,
                            if self.c.theme == i as u8 {
                                accent(ui)
                            } else {
                                tone(ui, 0xe2e3e7, 0x43444b)
                            },
                        ),
                        StrokeKind::Inside,
                    );
                    p.text(
                        r.center_bottom() - vec2(0., 12.),
                        Align2::CENTER_CENTER,
                        *name,
                        FontId::proportional(14.),
                        ui.visuals().text_color(),
                    );
                }
            });
        });
        card(ui, |ui| {
            title(ui, "强调色");
            ui.horizontal(|ui| {
                for (i, &(color, name)) in ACCENTS.iter().enumerate() {
                    let (r, a) = ui.allocate_exact_size(vec2(40., 44.), Sense::click());
                    if a.on_hover_text(name).clicked() {
                        self.c.accent = i as u8;
                    }
                    ui.painter().circle_filled(r.center(), 14., rgb(color));
                    if self.c.accent == i as u8 {
                        ui.painter()
                            .circle_stroke(r.center(), 18., Stroke::new(2_f32, rgb(color)));
                        ui.painter().circle_filled(r.center(), 4., Color32::WHITE);
                    }
                }
            });
            sub(ui, "外观即时保存，不中断蓝牙或收音。");
        });
        if before != (self.c.theme, self.c.accent) {
            style(ui.ctx(), &self.c);
            let mut next = self.saved.clone();
            next.theme = self.c.theme;
            next.accent = self.c.accent;
            match next.save_appearance() {
                Ok(()) => {
                    self.saved = next;
                    self.notice.clear()
                }
                Err(e) => self.notice = e,
            }
        }
    }
    fn mappings(&mut self, ui: &mut Ui, s: &Status) {
        if let Some((seq, time)) = self.learn {
            ui.ctx().request_repaint_after(Duration::from_millis(100));
            let code = s.report.1;
            if !s.connected || time.elapsed() > Duration::from_secs(8) {
                self.learn = None;
                self.source_note = "未收到蓝牙按键报告，请确认信号源键是否设置为红外控制。".into();
            } else if seq != s.report.0 {
                self.learn = None;
                self.source_note = if let Some((name, _)) = BUTTONS.iter().find(|b| b.1 == code) {
                    format!("收到{name} · 0x{code:04X}，未修改键码")
                } else {
                    self.c.source_usage = Some(code);
                    format!("已识别 0x{code:04X}，请保存并重连")
                };
            }
        }
        card(ui, |ui| {
            ui.horizontal(|ui| {
                ui.checkbox(&mut self.c.hid, "启用按键映射");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("桌面预设")
                        .on_hover_text("仅补全空白项：滚轮、左右方向、回车和窗口切换")
                        .clicked()
                    {
                        self.capture = None;
                        self.c.desktop_preset();
                    }
                });
            });
        });
        card(ui, |ui| {
            for (i, (name, _)) in BUTTONS.iter().enumerate() {
                let key = &mut self.c.maps[i];
                ui.horizontal(|ui| {
                    ui.add_sized(
                        [69., 30.],
                        Label::new(RichText::new(*name).color(if s.seen & (1 << i) != 0 {
                            tone(ui, 0x087d46, 0x35d577)
                        } else {
                            ui.visuals().text_color()
                        })),
                    )
                    .on_hover_text(format!("设备码 0x{:04X}", BUTTONS[i].1));
                    let mouse = crate::hotkey::MOUSE
                        .iter()
                        .find(|(k, _)| key.eq_ignore_ascii_case(k))
                        .map(|(_, n)| *n)
                        .or(match key.as_str() {
                            "WHEEL_LEFT" => Some("横滚向左"),
                            "WHEEL_RIGHT" => Some("横滚向右"),
                            _ => None,
                        });
                    let active = self.capture.is_some_and(|(row, _, _)| row == i);
                    if ui
                        .add_sized(
                            [62., 27.],
                            Button::new(if self.c.hold[i] { "按住" } else { "单击" }),
                        )
                        .clicked()
                    {
                        self.c.hold[i] = !self.c.hold[i];
                    }
                    if active {
                        let prompt = if self.held_mods.is_empty() {
                            "请按键或滚动…".into()
                        } else {
                            format!("{} + …", self.held_mods)
                        };
                        ui.add_sized(
                            [204., 27.],
                            Label::new(RichText::new(prompt).color(accent(ui))),
                        );
                    } else if let Some(label) = mouse {
                        ui.add_sized([204., 27.], Label::new(label));
                    } else {
                        ui.add_sized(
                            [204., 27.],
                            TextEdit::singleline(key)
                                .id_salt(("binding", i))
                                .horizontal_align(Align::Center),
                        );
                    }
                    let response = ui.add_sized(
                        [56., 27.],
                        Button::new(if active { "取消" } else { "捕获" }),
                    );
                    if response.clicked() {
                        response.surrender_focus();
                        self.notice.clear();
                        self.held_mods.clear();
                        self.capture =
                            (!active).then(|| (i, std::time::Instant::now(), response.rect));
                    } else if active {
                        if let Some((_, _, rect)) = &mut self.capture {
                            *rect = response.rect;
                        }
                    }
                    if !active && !key.is_empty() && ui.small_button("清除").clicked() {
                        key.clear();
                    }
                });
                if i == 13 {
                    ui.horizontal_wrapped(|ui| {
                        if ui
                            .add_enabled(
                                s.connected && self.saved.hid,
                                Button::new(if self.learn.is_some() {
                                    "取消识别"
                                } else {
                                    "识别信号源键"
                                }),
                            )
                            .on_disabled_hover_text("请先启用按键映射并连接")
                            .clicked()
                        {
                            self.learn = if self.learn.is_some() {
                                None
                            } else {
                                Some((s.report.0, std::time::Instant::now()))
                            };
                            self.source_note.clear();
                            self.capture = None;
                        }
                        if self.c.source_usage.is_some() && ui.small_button("重置键码").clicked()
                        {
                            self.c.source_usage = None;
                            self.learn = None;
                            self.source_note.clear();
                        }
                        if self.learn.is_some() {
                            sub(ui, "请在 8 秒内按一下遥控器的信号源键");
                        } else if !self.source_note.is_empty() {
                            sub(ui, &self.source_note);
                        }
                    });
                }
            }
        });
    }
    fn diagnostics(&mut self, ui: &mut Ui, s: &Status) {
        card(ui, |ui| {
            ui.checkbox(&mut self.c.block_media, "拦截已映射的返回和音量键")
                .on_hover_text("包括静音。连接期间也会影响其他键盘上对应的专用键。");
            ui.checkbox(&mut self.c.block_home, "拦截浏览器主页键")
                .on_hover_text("连接时也会拦截其他键盘的浏览器主页键");
            title(ui, "已配对蓝牙设备");
            for (name, a) in &s.devices {
                if ui
                    .selectable_label(self.c.address == *a, format!("{name}    {a}"))
                    .clicked()
                {
                    self.c.address = a.clone();
                    self.device_name = name.clone();
                }
            }
            ui.horizontal(|ui| {
                ui.label("地址");
                ui.add(
                    TextEdit::singleline(&mut self.c.address)
                        .desired_width(174.)
                        .hint_text("XX:XX:XX:XX:XX:XX"),
                );
                if ui
                    .add_enabled(!s.running, Button::new("重新扫描"))
                    .clicked()
                {
                    self.first = true;
                    self.e.send(Cmd::Scan)
                }
            });
            sub(
                ui,
                "请先在 Windows 中配对。连接前需退出旧客户端，不能共用蓝牙通道。",
            );
        });
        card(ui, |ui| {
            title(ui, "连接状态");
            for (a, b) in [
                ("蓝牙", &s.note),
                ("快捷键", &s.key),
                ("按键接口", &s.hid),
                ("最近按键", &s.last),
                ("系统键拦截", &s.guard),
            ] {
                ui.horizontal_wrapped(|ui| {
                    ui.label(a);
                    sub(ui, if b.is_empty() { "—" } else { b });
                });
            }
            sub(ui, format!("音频帧 {}    ·    16 kHz → 48 kHz", s.frames));
        });
    }
}
