impl eframe::App for App {
    fn logic(&mut self, ctx: &Context, _: &mut eframe::Frame) {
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
                    ui.label(RichText::new("RustMote").size(21.).strong());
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
                    ui.add_space(5.);
                    sub(ui, "RustMote    /    0.2.0");
                    if ui.button("退出程序").clicked() {
                        self.quit = true;
                        ui.ctx().request_repaint();
                    }
                    if self.tray.is_some() && ui.button("收起到托盘").clicked() {
                        unsafe {
                            ShowWindow(window(), SW_HIDE);
                        }
                    }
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
