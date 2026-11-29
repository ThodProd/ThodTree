use super::icons::{draw, Icon};
use super::sorting::Column;
use super::Action;
use super::App;
use super::{fmt_num, fmt_size};
use eframe::egui::{
    self, pos2, vec2, Align2, Button, Context, FontId, Key, Rect, ScrollArea, Sense, Ui,
};

const ROW_H: f32 = 34.0;

impl App {
    pub(super) fn table(&mut self, ui: &mut Ui, ctx: &Context) {
        self.documents.refresh(ctx);
        let busy = self.busy();
        let searching = !self.search.trim().is_empty();
        let mut act: Option<Action> = None;
        ui.spacing_mut().item_spacing.y = 0.0;

        // заголовок
        let (hr, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
        ui.painter()
            .rect_filled(hr, 8.0, ui.visuals().extreme_bg_color);
        let c = cols(hr);
        for (column, rect) in [
            (Column::Name, c.name),
            (Column::Size, c.size),
            (Column::Files, c.files),
            (Column::Share, c.bar),
        ] {
            let active = self.sort.column == column;
            let response = ui.interact(rect, ui.make_persistent_id(column.label()), Sense::click());
            let direction = if self.sort.ascending {
                "по возрастанию"
            } else {
                "по убыванию"
            };
            let accessible = if active {
                format!("{} · {direction}", column.label())
            } else {
                format!("Сортировать по столбцу «{}»", column.label())
            };
            response.widget_info(|| {
                egui::WidgetInfo::labeled(egui::WidgetType::Button, true, &accessible)
            });
            if response.hovered() || response.has_focus() {
                ui.painter()
                    .rect_filled(rect, 6.0, ui.visuals().selection.bg_fill);
            }
            if response.has_focus() {
                ui.painter()
                    .rect_stroke(rect.shrink(1.0), 6.0, ui.visuals().selection.stroke);
            }
            let color = if active {
                ui.visuals().hyperlink_color
            } else {
                ui.visuals().weak_text_color()
            };
            let y = rect.center().y;
            let align_left = matches!(column, Column::Name | Column::Share);
            let (x, alignment) = if align_left {
                (
                    rect.left() + if column == Column::Name { 12.0 } else { 0.0 },
                    Align2::LEFT_CENTER,
                )
            } else {
                (
                    rect.right() - if active { 13.0 } else { 0.0 },
                    Align2::RIGHT_CENTER,
                )
            };
            let label = ui.painter().text(
                pos2(x, y),
                alignment,
                column.label(),
                FontId::proportional(12.0),
                color,
            );
            if active {
                draw(
                    ui.painter(),
                    Icon::Sort(self.sort.ascending),
                    pos2(label.right() + 8.0, y),
                    color,
                );
            }
            if response.on_hover_text(accessible).clicked() {
                self.sort.choose(column);
                self.dirty = true;
            }
        }
        ui.add_space(4.0);

        let rows = &self.rows;
        let root_path = &self.root_path;
        ScrollArea::vertical()
            .auto_shrink([false, false])
            .show_rows(ui, ROW_H, rows.len(), |ui, range| {
                for i in range {
                    let row = &rows[i];
                    let (rect, resp) =
                        ui.allocate_exact_size(vec2(ui.available_width(), ROW_H), Sense::click());
                    let is_sel = self.selection.contains(&row.path);
                    let p = ui.painter();
                    if is_sel {
                        p.rect_filled(
                            rect.shrink2(vec2(0.0, 1.0)),
                            6.0,
                            ui.visuals().selection.bg_fill,
                        );
                    } else if resp.hovered() || resp.has_focus() {
                        p.rect_filled(rect, 6.0, ui.visuals().extreme_bg_color);
                    }
                    if resp.has_focus() {
                        p.rect_stroke(rect.shrink(1.0), 6.0, ui.visuals().selection.stroke);
                    }
                    p.hline(
                        rect.x_range().shrink(10.0),
                        rect.bottom(),
                        ui.visuals().widgets.noninteractive.bg_stroke,
                    );
                    resp.widget_info(|| {
                        egui::WidgetInfo::selected(
                            egui::WidgetType::SelectableLabel,
                            true,
                            is_sel,
                            format!("{} · {}", row.name, fmt_size(row.size)),
                        )
                    });
                    let c = cols(rect);
                    let cy = rect.center().y;
                    let x =
                        (rect.left() + 8.0 + row.depth as f32 * 16.0).min(c.name.right() - 72.0);

                    if row.expandable {
                        draw(
                            p,
                            Icon::Expand(row.open),
                            pos2(x + 5.0, cy),
                            ui.visuals().weak_text_color(),
                        );
                    }
                    let (icon, color) = if row.is_dir {
                        (Icon::Folder, ui.visuals().hyperlink_color)
                    } else {
                        (Icon::File, ui.visuals().weak_text_color())
                    };
                    let icon_center = pos2(x + 23.0, cy);
                    if let Some(texture) = (!row.is_dir)
                        .then(|| self.documents.get(&row.path, ctx))
                        .flatten()
                    {
                        p.image(
                            texture.id(),
                            Rect::from_center_size(icon_center, vec2(16.0, 16.0)),
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            egui::Color32::WHITE,
                        );
                    } else {
                        draw(p, icon, icon_center, color);
                    }
                    let name_clip = Rect::from_min_max(
                        pos2(x + 38.0, rect.top()),
                        pos2(c.name.right(), rect.bottom()),
                    );
                    let name_col = if row.hit {
                        ui.visuals().hyperlink_color
                    } else {
                        ui.visuals().text_color()
                    };
                    p.with_clip_rect(name_clip).text(
                        pos2(x + 38.0, cy),
                        Align2::LEFT_CENTER,
                        &row.name,
                        FontId::proportional(14.0),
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

                    let track = Rect::from_min_max(
                        pos2(c.bar.left(), cy - 2.5),
                        pos2(c.bar.right() - 57.0, cy + 2.5),
                    );
                    p.rect_filled(track, 2.5, ui.visuals().widgets.inactive.bg_stroke.color);
                    if row.frac > 0.0 {
                        let width = (track.width() * row.frac.clamp(0.0, 1.0)).max(2.0);
                        p.rect_filled(
                            Rect::from_min_size(track.min, vec2(width, track.height())),
                            2.5,
                            ui.visuals().hyperlink_color,
                        );
                    }
                    p.text(
                        pos2(c.bar.right(), cy),
                        Align2::RIGHT_CENTER,
                        format!("{:.1}%", row.frac * 100.0),
                        FontId::proportional(12.0),
                        ui.visuals().weak_text_color(),
                    );

                    // клики
                    if resp.clicked() {
                        let on_arrow = resp
                            .interact_pointer_pos()
                            .map_or(false, |pp| pp.x < x + 16.0);
                        let modifiers = ui.input(|input| input.modifiers);
                        act = Some(
                            if row.expandable
                                && !searching
                                && on_arrow
                                && !modifiers.ctrl
                                && !modifiers.shift
                            {
                                Action::Toggle(row.path.clone())
                            } else {
                                Action::Select(i, modifiers)
                            },
                        );
                        resp.request_focus();
                    }
                    if ((resp.double_clicked()
                        && ui.input(|input| !input.modifiers.ctrl && !input.modifiers.shift))
                        || (resp.has_focus()
                            && ui.input(|i| i.key_pressed(Key::ArrowRight))
                            && !row.open)
                        || (resp.has_focus()
                            && ui.input(|i| i.key_pressed(Key::ArrowLeft))
                            && row.open))
                        && row.expandable
                        && !searching
                    {
                        act = Some(Action::Toggle(row.path.clone()));
                    }
                    if resp.secondary_clicked() && !is_sel {
                        act = Some(Action::Select(i, egui::Modifiers::NONE));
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
                            let label = if is_sel && self.selection.len() > 1 {
                                format!("Удалить выбранные ({})…", fmt_num(self.selection.len()))
                            } else {
                                "Удалить…".into()
                            };
                            if ui.add_enabled(!busy, Button::new(label)).clicked() {
                                act = Some(Action::Delete(row.path.clone()));
                                ui.close_menu();
                            }
                        }
                    });
                    resp.on_hover_text(row.path.display().to_string());
                }
            });

        if let Some(a) = act {
            self.apply(a, ctx);
        }
    }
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
    let bar = mk(right - 146.0, right);
    let files = mk(bar.left() - 108.0, bar.left() - 24.0);
    let size = mk(files.left() - 104.0, files.left() - 16.0);
    let name = mk(r.left(), (size.left() - 16.0).max(r.left() + 40.0));
    Cols {
        name,
        files,
        bar,
        size,
    }
}
