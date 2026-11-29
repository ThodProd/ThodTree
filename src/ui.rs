use super::{fmt_num, fmt_size, shell, Action, App};
use eframe::egui::{
    self, pos2, vec2, Align, Align2, Button, Color32, Context, FontId, Key, Layout, Painter, Pos2,
    Rect, RichText, ScrollArea, Sense, Shape, Stroke, TextEdit, Ui,
};
use std::path::PathBuf;

const ROW_H: f32 = 26.0;
const RED: Color32 = Color32::from_rgb(193, 67, 78);

impl App {
    pub(super) fn top_panel(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("top").show(ctx, |ui| {
            if self.pending_delete.is_some() {
                ui.disable();
            }
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                let busy = self.busy();
                let choose = Button::new("Выбрать папку").fill(ui.visuals().selection.bg_fill);
                if ui.add_enabled(!busy, choose).clicked() {
                    if let Some(p) = rfd::FileDialog::new().pick_folder() {
                        self.path_input = p.display().to_string();
                        self.start_scan(p, true);
                    }
                }
                let w = (ui.available_width() - 126.0).max(120.0);
                let r = ui.add(
                    TextEdit::singleline(&mut self.path_input)
                        .desired_width(w)
                        .hint_text("Путь к папке или диску"),
                );
                let enter = r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
                if (ui.add_enabled(!busy, Button::new("Сканировать")).clicked() || enter) && !busy
                {
                    let p = PathBuf::from(self.path_input.trim().trim_matches('"'));
                    self.start_scan(p, true);
                }
            });
            ui.horizontal(|ui| {
                let r = ui.add(
                    TextEdit::singleline(&mut self.search)
                        .desired_width(226.0)
                        .hint_text("Имя файла или папки · Ctrl+F"),
                );
                if self.scanning.is_none()
                    && ui
                        .add_enabled(
                            !self.busy() && self.root.is_some(),
                            Button::new("Обновить (F5)"),
                        )
                        .clicked()
                {
                    let p = self.root_path.clone();
                    self.start_scan(p, true);
                }
                if self.scanning.is_some() && ui.button("Отменить").clicked() {
                    self.scanning = None;
                    self.status = "Сканирование отменено".into();
                }
                if self.focus_search {
                    r.request_focus();
                    self.focus_search = false;
                }
                if !self.search.is_empty() && ui.button("Сбросить").clicked() {
                    self.search.clear();
                }
                if ui.checkbox(&mut self.only_dirs, "Только папки").changed() {
                    self.dirty = true;
                }
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.menu_button("Меню проводника", |ui| {
                        if self.registered {
                            ui.label("Пункт «Просмотреть дерево весов» добавлен");
                            if ui.button("Убрать из контекстного меню").clicked()
                            {
                                match shell::set_enabled(false) {
                                    Ok(()) => self.registered = false,
                                    Err(e) => self.status = format!("Реестр: {e}"),
                                }
                                ui.close_menu();
                            }
                        } else {
                            ui.label("Пункт в контекстном меню не добавлен");
                            if ui.button("Добавить в контекстное меню").clicked()
                            {
                                match shell::set_enabled(true) {
                                    Ok(()) => self.registered = true,
                                    Err(e) => self.status = format!("Реестр: {e}"),
                                }
                                ui.close_menu();
                            }
                        }
                        ui.small(
                            "Windows 11: пункт находится в «Показать дополнительные параметры»",
                        );
                    });
                });
            });
            if let Some(s) = &self.scanning {
                let (counts, elapsed) = s.job.progress();
                ui.horizontal(|ui| {
                    ui.spinner();
                    ui.label(format!(
                        "Сканирование… файлов: {} · папок: {} · {} · {:.1} с",
                        fmt_num(counts.files),
                        fmt_num(counts.dirs),
                        fmt_size(counts.bytes),
                        elapsed.as_secs_f32()
                    ));
                });
            }
            ui.add_space(4.0);
        });
    }

    pub(super) fn bottom_panel(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if let Some(root) = &self.root {
                    ui.label(format!(
                        "Всего: {} · файлов: {} · скан: {:.1} с",
                        fmt_size(root.size),
                        fmt_num(root.files),
                        self.scan_secs
                    ));
                    ui.separator();
                }
                if !self.status.is_empty() {
                    ui.colored_label(
                        if self.status.starts_with("Ошибка") {
                            RED
                        } else {
                            ui.visuals().text_color()
                        },
                        &self.status,
                    );
                } else if let Some(sel) = &self.selected {
                    ui.label(sel.display().to_string());
                }
                if self.deleting {
                    ui.spinner();
                    ui.label("Удаление…");
                }
            });
        });
    }

    pub(super) fn central(&mut self, ctx: &Context) {
        egui::CentralPanel::default().show(ctx, |ui| {
            if self.pending_delete.is_some() {
                ui.disable();
            }
            if self.root.is_none() {
                ui.vertical_centered(|ui| {
                    ui.add_space(90.0);
                    ui.label("Выберите папку или диск — или перетащите папку в окно.");
                    ui.add_space(14.0);
                    if !self.busy() {
                        let drives = self.drives.clone();
                        ui.horizontal_wrapped(|ui| {
                            for d in drives {
                                if ui.button(&d).clicked() {
                                    self.path_input = d.clone();
                                    self.start_scan(PathBuf::from(d), true);
                                }
                            }
                        });
                    }
                });
                return;
            }
            if self.rows.is_empty() {
                ui.label("Ничего не найдено");
                return;
            }
            self.table(ui, ctx);
        });
    }

    fn table(&mut self, ui: &mut Ui, ctx: &Context) {
        let selected = self.selected.clone();
        let busy = self.busy();
        let searching = !self.search.trim().is_empty();
        let mut act: Option<Action> = None;
        ui.spacing_mut().item_spacing.y = 0.0;

        // заголовок
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 20.0), Sense::hover());
        let c = cols(hr);
        let wc = ui.visuals().weak_text_color();
        let f = FontId::proportional(12.0);
        let cy = hr.center().y;
        ui.painter().text(
            pos2(hr.left() + 30.0, cy),
            Align2::LEFT_CENTER,
            "Имя",
            f.clone(),
            wc,
        );
        ui.painter().text(
            pos2(c.files.right(), cy),
            Align2::RIGHT_CENTER,
            "Файлов",
            f.clone(),
            wc,
        );
        ui.painter().text(
            pos2(c.bar.left(), cy),
            Align2::LEFT_CENTER,
            "Доля от родителя",
            f.clone(),
            wc,
        );
        ui.painter().text(
            pos2(c.size.right(), cy),
            Align2::RIGHT_CENTER,
            "Размер",
            f,
            wc,
        );
        ui.separator();

        let rows = &self.rows;
        let root_path = &self.root_path;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for i in range {
                    let row = &rows[i];
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let is_sel = selected.as_ref() == Some(&row.path);
                    let p = ui.painter();
                    if is_sel {
                        p.rect_filled(rect, 0.0, ui.visuals().selection.bg_fill);
                    } else if resp.hovered() {
                        p.rect_filled(rect, 0.0, ui.visuals().widgets.hovered.weak_bg_fill);
                    }
                    let c = cols(rect);
                    let cy = rect.center().y;
                    let x =
                        (rect.left() + 8.0 + row.depth as f32 * 16.0).min(c.name.right() - 72.0);

                    if row.expandable {
                        arrow(
                            p,
                            pos2(x + 5.0, cy),
                            row.open,
                            ui.visuals().weak_text_color(),
                        );
                    }
                    icon(p, pos2(x + 20.0, cy), row.is_dir);
                    let name_clip = Rect::from_min_max(
                        pos2(x + 32.0, rect.top()),
                        pos2(c.name.right(), rect.bottom()),
                    );
                    let name_col = if row.hit {
                        ui.visuals().hyperlink_color
                    } else {
                        ui.visuals().text_color()
                    };
                    p.with_clip_rect(name_clip).text(
                        pos2(x + 32.0, cy),
                        Align2::LEFT_CENTER,
                        &row.name,
                        FontId::proportional(13.5),
                        name_col,
                    );

                    let small = FontId::proportional(12.5);
                    p.text(
                        pos2(c.files.right(), cy),
                        Align2::RIGHT_CENTER,
                        fmt_num(row.files),
                        small.clone(),
                        ui.visuals().weak_text_color(),
                    );
                    p.text(
                        pos2(c.size.right(), cy),
                        Align2::RIGHT_CENTER,
                        fmt_size(row.size),
                        small,
                        ui.visuals().text_color(),
                    );

                    // полоска доли
                    let br = Rect::from_min_max(
                        pos2(c.bar.left(), cy - 6.0),
                        pos2(c.bar.right(), cy + 6.0),
                    );
                    p.rect_filled(br, 2.0, Color32::from_gray(48));
                    if row.size > 0 {
                        let w = (br.width() * row.frac).max(2.0);
                        p.rect_filled(
                            Rect::from_min_size(br.left_top(), vec2(w, br.height())),
                            2.0,
                            heat(row.frac),
                        );
                    }
                    p.text(
                        br.center(),
                        Align2::CENTER_CENTER,
                        format!("{:.1}%", row.frac * 100.0),
                        FontId::proportional(10.0),
                        Color32::WHITE,
                    );

                    // клики
                    if resp.clicked() {
                        let on_arrow = resp
                            .interact_pointer_pos()
                            .map_or(false, |pp| pp.x < x + 16.0);
                        act = Some(if row.expandable && !searching && on_arrow {
                            Action::Toggle(row.path.clone())
                        } else {
                            Action::Select(row.path.clone())
                        });
                    }
                    if resp.double_clicked() && row.expandable && !searching {
                        act = Some(Action::Toggle(row.path.clone()));
                    }
                    if resp.secondary_clicked() {
                        act = Some(Action::Select(row.path.clone()));
                    }
                    resp.context_menu(|ui| {
                        let is_root = &row.path == root_path;
                        if ui.button("Открыть расположение").clicked() {
                            act = Some(Action::OpenLoc(row.path.clone()));
                            ui.close_menu();
                        }
                        if ui
                            .button(if row.is_dir {
                                "Открыть папку"
                            } else {
                                "Открыть файл"
                            })
                            .clicked()
                        {
                            act = Some(Action::Open(row.path.clone()));
                            ui.close_menu();
                        }
                        if row.is_dir
                            && ui
                                .add_enabled(!busy, Button::new("Пересканировать"))
                                .clicked()
                        {
                            act = Some(Action::Rescan(row.path.clone()));
                            ui.close_menu();
                        }
                        if row.expandable
                            && !searching
                            && ui
                                .button(if row.open {
                                    "Свернуть"
                                } else {
                                    "Развернуть"
                                })
                                .clicked()
                        {
                            act = Some(Action::Toggle(row.path.clone()));
                            ui.close_menu();
                        }
                        if ui.button("Копировать путь").clicked() {
                            act = Some(Action::Copy(row.path.clone()));
                            ui.close_menu();
                        }
                        if !is_root {
                            ui.separator();
                            if ui.add_enabled(!busy, Button::new("Удалить…")).clicked() {
                                act = Some(Action::Delete(row.path.clone(), false));
                                ui.close_menu();
                            }
                        }
                    });
                }
            });

        if let Some(a) = act {
            self.apply(a, ctx);
        }
    }

    pub(super) fn delete_dialog(&mut self, ctx: &Context) {
        let (mut confirm, mut cancel) = (false, false);
        let mut open = true;
        if let Some(pd) = &mut self.pending_delete {
            egui::Window::new("Удаление")
                .open(&mut open)
                .collapsible(false)
                .resizable(false)
                .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
                .show(ctx, |ui| {
                    ui.set_max_width(520.0);
                    ui.label(if pd.is_dir {
                        "Удалить папку со всем содержимым?"
                    } else {
                        "Удалить файл?"
                    });
                    ui.add_space(4.0);
                    ui.label(RichText::new(pd.path.display().to_string()).monospace());
                    ui.add_space(4.0);
                    ui.label(if pd.is_dir {
                        format!(
                            "Размер: {} · файлов: {}",
                            fmt_size(pd.size),
                            fmt_num(pd.files)
                        )
                    } else {
                        format!("Размер: {}", fmt_size(pd.size))
                    });
                    ui.checkbox(&mut pd.permanent, "Удалить навсегда (минуя корзину)");
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        if ui.button("Отмена").clicked() {
                            cancel = true;
                        }
                        let label = if pd.permanent {
                            "Удалить навсегда"
                        } else {
                            "В корзину"
                        };
                        let button = Button::new(RichText::new(label).color(Color32::WHITE))
                            .fill(Color32::from_rgb(185, 47, 58));
                        if ui.add(button).clicked()
                            && !ui.input(|input| input.key_pressed(Key::Enter))
                        {
                            confirm = true;
                        }
                    });
                });
        }
        if self.pending_delete.is_some() && ctx.input(|i| i.key_pressed(Key::Escape)) {
            cancel = true;
        }
        if confirm {
            if let Some(pd) = self.pending_delete.take() {
                self.run_delete(pd, ctx);
            }
        } else if cancel || !open {
            self.pending_delete = None;
        }
    }
}

pub(super) fn visuals(dark: bool) -> egui::Visuals {
    let rgb = Color32::from_rgb;
    let (mut style, panel, surface, text, line, accent, selection) = if dark {
        (
            egui::Visuals::dark(),
            rgb(28, 29, 32),
            rgb(37, 38, 42),
            rgb(236, 237, 240),
            rgb(48, 49, 54),
            rgb(129, 170, 255),
            rgb(41, 56, 79),
        )
    } else {
        (
            egui::Visuals::light(),
            Color32::WHITE,
            rgb(247, 248, 250),
            rgb(36, 38, 43),
            rgb(232, 233, 237),
            rgb(37, 94, 194),
            rgb(234, 241, 255),
        )
    };
    style.panel_fill = panel;
    style.window_fill = panel;
    style.extreme_bg_color = surface;
    style.override_text_color = Some(text);
    style.window_rounding = egui::Rounding::same(12.0);
    style.window_stroke = Stroke::new(1.0_f32, line);
    style.hyperlink_color = accent;
    style.selection.bg_fill = selection;
    style.selection.stroke = Stroke::new(1.0_f32, accent);
    for widget in [
        &mut style.widgets.inactive,
        &mut style.widgets.hovered,
        &mut style.widgets.active,
    ] {
        widget.rounding = egui::Rounding::same(8.0);
    }
    style.widgets.inactive.bg_fill = surface;
    style.widgets.inactive.weak_bg_fill = surface;
    style.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, line);
    style.widgets.active.bg_stroke = Stroke::new(1.0_f32, accent);
    style
}

struct Cols {
    name: Rect,
    files: Rect,
    bar: Rect,
    size: Rect,
}

fn cols(r: Rect) -> Cols {
    let right = r.right() - 14.0;
    let mk = |l: f32, rr: f32| Rect::from_min_max(pos2(l, r.top()), pos2(rr, r.bottom()));
    let size = mk(right - 86.0, right);
    let bar = mk(size.left() - 10.0 - 140.0, size.left() - 10.0);
    let files = mk(bar.left() - 10.0 - 80.0, bar.left() - 10.0);
    let name = mk(r.left(), (files.left() - 10.0).max(r.left() + 40.0));
    Cols {
        name,
        files,
        bar,
        size,
    }
}

fn arrow(p: &Painter, c: Pos2, open: bool, col: Color32) {
    let s = 4.0;
    let pts = if open {
        vec![
            pos2(c.x - s, c.y - s * 0.5),
            pos2(c.x + s, c.y - s * 0.5),
            pos2(c.x, c.y + s * 0.7),
        ]
    } else {
        vec![
            pos2(c.x - s * 0.5, c.y - s),
            pos2(c.x - s * 0.5, c.y + s),
            pos2(c.x + s * 0.7, c.y),
        ]
    };
    p.add(Shape::convex_polygon(pts, col, Stroke::NONE));
}

fn icon(p: &Painter, c: Pos2, is_dir: bool) {
    if is_dir {
        let col = Color32::from_rgb(230, 184, 72);
        let r = Rect::from_center_size(c, vec2(14.0, 10.0));
        p.rect_filled(r, 2.0, col);
        p.rect_filled(
            Rect::from_min_size(r.left_top() - vec2(0.0, 2.0), vec2(6.0, 3.0)),
            1.0,
            col,
        );
    } else {
        let r = Rect::from_center_size(c, vec2(10.0, 13.0));
        p.rect_filled(r, 1.5, Color32::from_gray(150));
        p.rect_filled(r.shrink(2.0), 0.0, Color32::from_gray(205));
    }
}

/// Цвет полоски: от зелёного (мало) к красному (много).
fn heat(f: f32) -> Color32 {
    let t = f.clamp(0.0, 1.0);
    Color32::from_rgb(
        (60.0 + 195.0 * t) as u8,
        (175.0 - 100.0 * t) as u8,
        (95.0 - 45.0 * t) as u8,
    )
}
