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
const BLUE: Color32 = Color32::from_rgb(0, 108, 236);
const MUTED: Color32 = Color32::from_rgb(99, 111, 132);
const INK: Color32 = Color32::from_rgb(26, 35, 53);
const PAPER: Color32 = Color32::from_rgb(245, 246, 250);
const PAGES: [&str; 4] = ["设备概览", "语音与音频", "按键映射", "连接诊断"];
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
        ("dictate", "听写中转"),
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
        if matches!(e.id.0.as_str(), "show" | "dictate" | "quit") {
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
    let mut style = Style {
        visuals: Visuals::light(),
        ..Default::default()
    };
    style.visuals.override_text_color = Some(INK);
    style.visuals.widgets.inactive.bg_fill = Color32::from_rgb(237, 241, 247);
    style.visuals.selection.bg_fill = BLUE;
    style.spacing.button_padding = vec2(12., 6.);
    style.spacing.item_spacing = vec2(10., 9.);
    style.spacing.interact_size.y = 29.;
    for t in [TextStyle::Button, TextStyle::Body] {
        style.text_styles.insert(t, FontId::proportional(14.));
    }
    ctx.set_global_style(style);
}
fn card(ui: &mut Ui, body: impl FnOnce(&mut Ui)) {
    Frame::new()
        .fill(Color32::WHITE)
        .stroke(Stroke::new(1_f32, Color32::from_rgb(226, 230, 238)))
        .corner_radius(15)
        .inner_margin(17)
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            body(ui);
        });
}
fn title(ui: &mut Ui, t: &str) {
    ui.label(RichText::new(t).size(16.).strong());
}
fn sub(ui: &mut Ui, t: impl Into<String>) {
    ui.label(RichText::new(t).color(MUTED).size(13.));
}
fn action(ui: &mut Ui, t: &str) -> bool {
    ui.add(
        Button::new(RichText::new(t).color(Color32::WHITE))
            .fill(BLUE)
            .corner_radius(10)
            .min_size(vec2(96., 34.)),
    )
    .clicked()
}
fn wave(ui: &mut Ui, r: Rect, v: &[f32], live: bool) {
    let p = ui.painter();
    let space = r.width() / v.len() as f32;
    for (i, &a) in v.iter().enumerate() {
        let h = if live { 3. + a.sqrt() * r.height() } else { 3. };
        let x = r.left() + space * (i as f32 + 0.5);
        p.rect_filled(
            Rect::from_center_size(pos2(x, r.center().y), vec2(space * 0.52, h)),
            3,
            if live {
                BLUE
            } else {
                Color32::from_rgb(197, 211, 234)
            },
        );
    }
}
fn remote(ui: &mut Ui) {
    let (r, _) = ui.allocate_exact_size(vec2(115., 152.), Sense::hover());
    let p = ui.painter();
    let o = r.center();
    let c = |x, y| o + vec2(x, y);
    let grey = Color32::from_rgb(217, 224, 234);
    p.circle_filled(o, 57., Color32::from_rgb(227, 239, 255));
    for i in (0..5).rev() {
        p.rect_filled(
            Rect::from_center_size(c(1., 2. + i as f32), vec2(55. + i as f32, 143.)),
            29,
            Color32::from_black_alpha(6),
        );
    }
    p.rect_filled(
        Rect::from_center_size(o, vec2(56., 144.)),
        28,
        Color32::WHITE,
    );
    p.circle_filled(c(0., -43.), 23., grey);
    p.circle_filled(c(0., -43.), 14., Color32::WHITE);
    for y in [-7., 13., 33., 53.] {
        for x in [-11., 11.] {
            let mic = y == -7. && x > 0.;
            p.circle_filled(c(x, y), 8., if mic { BLUE } else { grey });
            if mic {
                for i in -1i32..=1 {
                    p.rect_filled(
                        Rect::from_center_size(
                            c(x + 3. * i as f32, y),
                            vec2(1.6, 9. - 4. * i.abs() as f32),
                        ),
                        1,
                        Color32::WHITE,
                    );
                }
            }
        }
    }
}
pub struct App {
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
    probe: String,
    focus_probe: bool,
    start_hidden: bool,
}
impl App {
    pub fn new(ctx: &Context) -> Self {
        font(ctx);
        let (tx, rx) = channel();
        let mut notice = String::new();
        let tray = tray(ctx, tx)
            .map_err(|e| notice = format!("托盘不可用：{e}"))
            .ok();
        let mut c = Config::read();
        let e = Engine::new();
        let trial = std::env::args().any(|a| a == "--trial");
        if trial {
            c.hid = true;
        }
        if c.auto && c.validate().is_ok() && !trial {
            e.send(Cmd::Connect(Box::new(c.clone())))
        }
        Self {
            e,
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
            probe: String::new(),
            focus_probe: false,
            start_hidden: std::env::args().any(|a| a == "--tray"),
        }
    }
    fn apply(&mut self, connect: bool) {
        match self.c.save() {
            Ok(()) => {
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
        card(ui, |ui| {
            ui.horizontal(|ui| {
                remote(ui);
                ui.add_space(7.);
                ui.vertical(|ui| {
                    ui.add_space(8.);
                    ui.label(RichText::new(&self.device_name).size(20.).strong());
                    let color = if s.connected {
                        Color32::from_rgb(0, 137, 87)
                    } else {
                        MUTED
                    };
                    ui.label(
                        RichText::new(if s.talking {
                            "收音中"
                        } else if s.note.is_empty() {
                            "正在读取配对设备…"
                        } else {
                            &s.note
                        })
                        .color(color)
                        .size(14.),
                    );
                    sub(
                        ui,
                        format!(
                            "蓝牙 LE   /   ATVV 1.0   /   {}",
                            s.battery
                                .map(|b| format!("电量 {b}%"))
                                .unwrap_or("电量未知".into())
                        ),
                    );
                    ui.horizontal(|ui| {
                        if s.running {
                            if ui.button("断开连接").clicked() {
                                self.e.send(Cmd::Stop);
                                self.notice.clear();
                            }
                        } else if action(ui, "连接遥控器") {
                            self.apply(true)
                        }
                        if ui.button("选择设备").clicked() {
                            self.page = 3;
                        }
                    });
                });
            });
        });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                title(ui, "实时电平");
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    sub(
                        ui,
                        if s.cable {
                            "VB-CABLE  /  48 kHz"
                        } else {
                            "未检测到 VB-CABLE"
                        },
                    )
                });
            });
            let (r, _) = ui.allocate_exact_size(vec2(ui.available_width(), 45.), Sense::hover());
            wave(ui, r, &self.history, s.talking);
            sub(
                ui,
                format!(
                    "{} 次收音     最近 {} 帧   ·   {:.2} 秒",
                    s.count,
                    s.frames,
                    s.frames as f32 * 0.016
                ),
            );
        });
        card(ui, |ui| {
            ui.horizontal(|ui| {
                title(ui, "语音键");
                ui.label(if self.c.audio_only {
                    "仅传输音频".into()
                } else {
                    format!(
                        "{}   {}",
                        if self.c.tap { "点按" } else { "长按" },
                        self.c.shortcut
                    )
                });
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui.button("设置").clicked() {
                        self.page = 1;
                    }
                });
            });
            sub(
                ui,
                if s.key.is_empty() {
                    "按住遥控器语音键说话，松开结束。"
                } else {
                    &s.key
                },
            );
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
            ui.horizontal(|ui| {
                ui.add(TextEdit::singleline(&mut self.c.shortcut).desired_width(176.));
                for (n, k) in [
                    ("微信", "CTRL + LWIN"),
                    ("右 Ctrl", "RCTRL"),
                    ("右 Alt", "RALT"),
                ] {
                    if ui.button(n).clicked() {
                        self.c.shortcut = k.into();
                        self.c.tap = false;
                        self.c.audio_only = false;
                    }
                }
            });
            sub(
                ui,
                "与输入法保持一致。如 CTRL + LWIN、WIN + BACKSLASH、F8。",
            );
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
            sub(
                ui,
                "输入法录音设备请选择 CABLE Output。仅向 CABLE Input 输出。",
            );
        });
        card(ui, |ui| {
            ui.checkbox(&mut self.c.auto, "打开 RustMote 后自动连接");
            sub(ui, "关闭或最小化窗口会收起到系统托盘，双击图标恢复。");
        });
    }
    fn mappings(&mut self, ui: &mut Ui, s: &Status) {
        card(ui, |ui| {
            ui.checkbox(&mut self.c.hid, "启用普通按键映射（实验性）");
            sub(
                ui,
                "仅读取所选遥控器的标准 HID 报告，不屏蔽原生动作。请留意双触发。",
            );
            sub(ui, format!("{}   {}", s.hid, s.last));
        });
        card(ui, |ui| {
            sub(ui, "输入键名或组合键，留空保留原功能。保存后重新连接生效。");
            Grid::new("buttons")
                .num_columns(4)
                .spacing([12., 8.])
                .show(ui, |ui| {
                    for (i, (name, _)) in BUTTONS.iter().enumerate() {
                        ui.label(*name);
                        ui.add(
                            TextEdit::singleline(&mut self.c.maps[i])
                                .desired_width(125.)
                                .hint_text("不映射"),
                        );
                        if i % 2 == 1 {
                            ui.end_row()
                        }
                    }
                });
        });
    }
    fn diagnostics(&mut self, ui: &mut Ui, s: &Status) {
        card(ui, |ui| {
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
            ui.horizontal(|ui| {
                title(ui, "听写中转");
                if ui
                    .add_enabled(!self.probe.is_empty(), Button::new("复制并收起"))
                    .clicked()
                {
                    ui.ctx().copy_text(self.probe.clone());
                    if self.tray.is_some() {
                        ui.ctx().send_viewport_cmd(ViewportCommand::Visible(false));
                    }
                }
                if ui.button("清空").clicked() {
                    self.probe.clear();
                    self.focus_probe = true;
                }
            });
            let response = ui.add(
                TextEdit::multiline(&mut self.probe)
                    .desired_width(f32::INFINITY)
                    .desired_rows(2)
                    .hint_text("点这里，再按住遥控器语音键…"),
            );
            if self.focus_probe {
                response.request_focus();
                response.scroll_to_me(Some(Align::Center));
                self.focus_probe = false;
            }
            sub(ui, format!("发键：{}", s.key));
            sub(
                ui,
                "在此听写后可复制，回 Kettu 按 Ctrl + V 粘贴。输入内容不写入磁盘。",
            );
        });
    }
}
