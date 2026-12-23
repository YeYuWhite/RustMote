impl eframe::App for App {
    fn raw_input_hook(&mut self, ctx: &Context, input: &mut RawInput) {
        self.capture_key(ctx, input);
    }
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
        if self.page != 1 || !ctx.input(|i| i.focused) {
            self.audio_panel.meter = None;
        }
        if self.page != 2 {
            self.learn = None;
        }
        while let Ok(a) = self.rx.try_recv() {
            match a.as_str() {
                "quit" => self.quit = true,
                "start" => self.apply(true),
                "stop" => self.e.send(Cmd::Stop),
                _ => (),
            }
        }
        if self.quit {
            ctx.send_viewport_cmd(ViewportCommand::Close);
            return;
        }
        let (close, min) = ctx.input(|i| {
            (
                i.viewport().close_requested(),
                i.viewport().minimized == Some(true),
            )
        });
        if self.tray.is_some() {
            if self.start_hidden {
                self.start_hidden = false;
                ctx.send_viewport_cmd(ViewportCommand::Visible(false));
            }
            if close {
                ctx.send_viewport_cmd(ViewportCommand::CancelClose)
            }
            if (close || min) && !self.restoring {
                unsafe {
                    let h = window();
                    if !h.is_null() {
                        if IsIconic(h) != 0 {
                            ShowWindow(h, SW_SHOWNOACTIVATE);
                        }
                        ShowWindow(h, SW_HIDE);
                        self.restoring = true;
                    }
                }
            }
            if !min && !close {
                self.restoring = false;
            }
        }

        let s = self.e.status();
        if self.notice == "正在应用设置…" && (!s.note.is_empty() || s.running) {
            self.notice.clear();
        }
        if self.first && !s.devices.is_empty() {
            if let Some((n, a)) = s.devices.iter().find(|(n, a)| {
                *a == self.c.address
                    || (self.c.address.is_empty() && n.to_ascii_lowercase().contains("remote"))
            }) {
                self.c.address = a.clone();
                self.device_name = n.clone();
                if std::env::args().any(|x| x == "--trial") {
                    self.e.send(Cmd::Connect(Box::new(self.c.clone())));
                }
            }
            self.first = false;
        }
    }
    fn ui(&mut self, root: &mut Ui, _: &mut eframe::Frame) {
        let s = self.e.status();
        if s.talking {
            self.history.rotate_left(1);
            self.history[61] = s.level;
        } else {
            self.history.fill(0.)
        }
        root.ctx()
            .request_repaint_after(Duration::from_millis(if s.talking { 35 } else { 400 }));
        Panel::left("nav")
            .resizable(false)
            .exact_size(199.)
            .frame(
                Frame::new()
                    .fill(tone(root, 0xe9eaef, 0x242427))
                    .inner_margin(14),
            )
            .show_inside(root, |ui| {
                ui.add_space(16.);
                ui.horizontal(|ui| {
                    let (r, _) = ui.allocate_exact_size(vec2(35., 35.), Sense::hover());
                    let p = ui.painter();
                    p.rect_filled(r, 10, accent(ui));
                    for (i, h) in [8., 15., 23., 13., 8.].iter().enumerate() {
                        p.rect_filled(
                            Rect::from_center_size(
                                r.center() + vec2(i as f32 * 5. - 10., 0.),
                                vec2(2.8, *h),
                            ),
                            2,
                            Color32::WHITE,
                        );
                    }
                    ui.label(RichText::new("RustMote").size(21.).strong())
                        .on_hover_text(concat!("RustMote v", env!("CARGO_PKG_VERSION")));
                });
                ui.add_space(25.);
                for (i, label) in PAGES.iter().enumerate() {
                    let (r, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), 39.), Sense::click());
                    if resp.clicked() {
                        self.page = i
                    }
                    let sel = self.page == i;
                    let p = ui.painter();
                    if sel || resp.hovered() {
                        p.rect_filled(
                            r,
                            10,
                            if sel {
                                accent(ui)
                            } else {
                                tone(ui, 0xf7f7fa, 0x343438)
                            },
                        );
                    }
                    let c = if sel {
                        Color32::WHITE
                    } else {
                        ui.visuals().text_color()
                    };
                    let center = pos2(r.left() + 22., r.center().y);
                    let line = Stroke::new(1.7_f32, c);
                    match i {
                        0 => {
                            p.rect_stroke(
                                Rect::from_center_size(center, vec2(12., 21.)),
                                6,
                                line,
                                StrokeKind::Inside,
                            );
                            p.circle_stroke(center - vec2(0., 4.), 3., line);
                        }
                        1 => {
                            for j in -2i32..=2 {
                                let h = [9., 6., 3.][j.unsigned_abs() as usize];
                                p.line_segment(
                                    [
                                        center + vec2(j as f32 * 4., -h),
                                        center + vec2(j as f32 * 4., h),
                                    ],
                                    line,
                                );
                            }
                        }
                        2 => {
                            for x in [-5., 5.] {
                                for y in [-5., 5.] {
                                    p.rect_stroke(
                                        Rect::from_center_size(center + vec2(x, y), vec2(8., 8.)),
                                        2,
                                        line,
                                        StrokeKind::Inside,
                                    );
                                }
                            }
                        }
                        4 => {
                            p.circle_stroke(center, 9., line);
                            p.circle_filled(center, 5., c);
                        }
                        _ => {
                            p.circle_stroke(center, 9., line);
                            p.circle_filled(center - vec2(0., 4.), 1.3, c);
                            p.line_segment([center, center + vec2(0., 5.)], line);
                        }
                    }
                    p.text(
                        center + vec2(21., 0.),
                        Align2::LEFT_CENTER,
                        *label,
                        FontId::proportional(15.),
                        c,
                    );
                }
                ui.with_layout(Layout::bottom_up(Align::LEFT), |ui| {
                    ui.add_space(3.);
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = 5.;
                        for (exit, label) in [(false, "收起"), (true, "退出")] {
                            if !exit && self.tray.is_none() {
                                continue;
                            }
                            let (r, response) =
                                ui.allocate_exact_size(vec2(82., 34.), Sense::click());
                            let response = response.on_hover_text(if exit {
                                "退出 RustMote"
                            } else {
                                "收起到系统托盘"
                            });
                            let p = ui.painter();
                            let hovered = response.hovered() || response.has_focus();
                            if hovered {
                                p.rect_filled(r, 8, ui.visuals().widgets.hovered.weak_bg_fill);
                            }
                            let ink = if hovered && exit {
                                tone(ui, 0xc5332a, 0xff756b)
                            } else if hovered {
                                ui.visuals().text_color()
                            } else {
                                tone(ui, 0x585960, 0xb5b5bc)
                            };
                            let o = r.center() - vec2(20., 0.);
                            let stroke = Stroke::new(1.45_f32, ink);
                            if exit {
                                p.add(Shape::line(
                                    (0..=24)
                                        .map(|i| {
                                            let a = -1.0 + i as f32 * 5.14 / 24.;
                                            o + vec2(a.cos(), a.sin()) * 6.4
                                        })
                                        .collect(),
                                    stroke,
                                ));
                                p.line_segment([o - vec2(0., 8.), o - vec2(0., 1.)], stroke);
                            } else {
                                p.line_segment([o - vec2(0., 7.), o + vec2(0., 2.)], stroke);
                                p.add(Shape::line(
                                    vec![o + vec2(-4., -2.), o + vec2(0., 2.), o + vec2(4., -2.)],
                                    stroke,
                                ));
                                p.add(Shape::line(
                                    vec![
                                        o + vec2(-7., 2.),
                                        o + vec2(-7., 6.),
                                        o + vec2(7., 6.),
                                        o + vec2(7., 2.),
                                    ],
                                    stroke,
                                ));
                            }
                            p.text(
                                r.center() + vec2(9., 0.),
                                Align2::CENTER_CENTER,
                                label,
                                FontId::proportional(14.),
                                ink,
                            );
                            if response.clicked() {
                                if exit {
                                    self.quit = true;
                                    ui.ctx().request_repaint();
                                } else {
                                    unsafe {
                                        ShowWindow(window(), SW_HIDE);
                                    }
                                }
                            }
                        }
                    });
                    ui.add_space(6.);
                    ui.separator();
                });
            });
        CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(tone(root, 0xf5f5f7, 0x1b1b1d))
                    .inner_margin(Margin::symmetric(26, 21)),
            )
            .show_inside(root, |ui| {
                ui.horizontal(|ui| {
                    ui.label(RichText::new(PAGES[self.page]).size(25.).strong());
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if (1..=3).contains(&self.page) {
                            if action(
                                ui,
                                if s.running {
                                    "保存并重连"
                                } else {
                                    "保存设置"
                                },
                            ) {
                                self.apply(s.running)
                            }
                        } else if self.page == 0 && ui.button("外观").clicked() {
                            self.page = 4;
                        }
                    });
                });
                if !self.notice.is_empty() && !(self.notice == "正在应用设置…" && s.running)
                {
                    sub(ui, &self.notice)
                }
                ui.add_space(7.);
                ScrollArea::vertical()
                    .id_salt(self.page)
                    .auto_shrink([false, false])
                    .show(ui, |ui| match self.page {
                        0 => self.dashboard(ui, &s),
                        1 => self.sound(ui),
                        2 => self.mappings(ui, &s),
                        3 => self.diagnostics(ui, &s),
                        _ => self.appearance(ui),
                    });
            });
    }
}
