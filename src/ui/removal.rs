use super::{
    fmt_num, fmt_size,
    icons::{button, Icon},
    theme::weight,
    App, Msg, Row,
};
use crate::shell;
use eframe::egui::{
    self, vec2, Align, Align2, Button, Color32, Context, Key, Layout, RichText, ScrollArea,
};
use std::collections::HashSet;
use std::path::{Path, PathBuf};

pub(super) struct PendingDelete {
    targets: Vec<DeleteTarget>,
    permanent: bool,
}

struct DeleteTarget {
    path: PathBuf,
    size: u64,
    is_dir: bool,
}

pub(super) struct DeletionReport {
    pub removed: Vec<PathBuf>,
    pub failed: usize,
    pub first_error: Option<String>,
}

impl App {
    pub(super) fn ask_delete(&mut self, permanent: bool) {
        if self.busy() {
            return;
        }
        let targets = deletion_targets(&self.rows, &self.selection, &self.root_path);
        if !targets.is_empty() {
            self.pending_delete = Some(PendingDelete { targets, permanent });
        }
    }

    pub(super) fn delete_dialog(&mut self, ctx: &Context) {
        let Some(pending) = self.pending_delete.as_mut() else {
            return;
        };
        let mut cancel =
            ctx.input_mut(|input| input.consume_key(egui::Modifiers::NONE, Key::Escape));
        let mut confirm = false;
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Middle,
            egui::Id::new("deletion-shade"),
        ))
        .rect_filled(ctx.screen_rect(), 0.0, Color32::from_black_alpha(90));
        let frame = egui::Frame::window(&ctx.style())
            .inner_margin(24.0)
            .rounding(14.0);
        egui::Window::new("Удаление")
            .title_bar(false)
            .resizable(false)
            .movable(false)
            .order(egui::Order::Foreground)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .frame(frame)
            .show(ctx, |ui| {
                ui.set_width(480.0);
                ui.horizontal(|ui| {
                    ui.label(weight("Удаление", 23.0));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        cancel |= button(ui, Icon::Close, "Закрыть · Esc", true, false).clicked();
                    });
                });
                let count = pending.targets.len();
                let bytes = pending
                    .targets
                    .iter()
                    .fold(0u64, |size, entry| size.saturating_add(entry.size));
                ui.label(
                    RichText::new(format!(
                        "Элементов {}  ·  {}",
                        fmt_num(count),
                        fmt_size(bytes)
                    ))
                    .weak(),
                );
                ui.add_space(12.0);
                egui::Frame::none()
                    .fill(ui.visuals().extreme_bg_color)
                    .rounding(8.0)
                    .inner_margin(10.0)
                    .show(ui, |ui| {
                        ScrollArea::vertical()
                            .max_height(144.0)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                for item in &pending.targets {
                                    let path = item.path.display().to_string();
                                    ui.add(egui::Label::new(&path).truncate())
                                        .on_hover_text(path);
                                }
                            });
                    });
                ui.add_space(12.0);
                if pending.targets.iter().any(|item| item.is_dir) {
                    ui.label(RichText::new("Папки будут удалены со всем содержимым.").weak());
                }
                ui.checkbox(&mut pending.permanent, "Удалить без корзины");
                if pending.permanent {
                    ui.label(
                        RichText::new("Восстановить эти элементы из корзины будет невозможно.")
                            .weak(),
                    );
                }
                ui.add_space(12.0);
                ui.separator();
                ui.add_space(8.0);
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let text = if pending.permanent {
                        "Удалить навсегда"
                    } else {
                        "В корзину"
                    };
                    let (fill, text_color) = if pending.permanent {
                        (Color32::from_rgb(185, 47, 58), Color32::WHITE)
                    } else {
                        (ui.visuals().selection.bg_fill, ui.visuals().hyperlink_color)
                    };
                    let action = Button::new(RichText::new(text).color(text_color))
                        .fill(fill)
                        .min_size(vec2(116.0, 36.0));
                    confirm = ui.add(action).clicked()
                        && !ui.input(|input| input.key_pressed(Key::Enter));
                    cancel |= ui
                        .add(Button::new("Отмена").min_size(vec2(92.0, 36.0)))
                        .clicked();
                });
            });
        if cancel {
            self.pending_delete = None;
        } else if confirm {
            if let Some(pending) = self.pending_delete.take() {
                self.run_delete(pending, ctx);
            }
        }
    }

    fn run_delete(&mut self, pending: PendingDelete, ctx: &Context) {
        self.deleting = true;
        let root = self.root_path.clone();
        let tx = self.tx.clone();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let mut report = DeletionReport {
                removed: Vec::new(),
                failed: 0,
                first_error: None,
            };
            for target in pending.targets {
                let result = shell::validate_deletion(&root, &target.path, target.is_dir)
                    .map_err(|error| error.to_string())
                    .and_then(|()| {
                        if !pending.permanent {
                            return trash::delete(&target.path).map_err(|error| error.to_string());
                        }
                        if target.is_dir {
                            std::fs::remove_dir_all(&target.path)
                        } else {
                            std::fs::remove_file(&target.path)
                        }
                        .map_err(|error| error.to_string())
                    });
                match result {
                    Ok(()) => report.removed.push(target.path),
                    Err(error) => {
                        report.failed += 1;
                        report
                            .first_error
                            .get_or_insert_with(|| format!("{} — {error}", target.path.display()));
                    }
                }
            }
            let _ = tx.send(Msg::Deleted(report));
            ctx.request_repaint();
        });
    }
}

fn deletion_targets(
    rows: &[Row],
    selection: &super::selection::Selection,
    root: &Path,
) -> Vec<DeleteTarget> {
    let selected: HashSet<_> = rows
        .iter()
        .filter(|row| row.path != root && selection.contains(&row.path))
        .map(|row| row.path.as_path())
        .collect();
    rows.iter()
        .filter(|row| selected.contains(row.path.as_path()))
        .filter(|row| {
            !row.path
                .ancestors()
                .skip(1)
                .any(|parent| selected.contains(parent))
        })
        .map(|row| DeleteTarget {
            path: row.path.clone(),
            size: row.size,
            is_dir: row.is_dir,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::selection::Selection;

    #[test]
    fn deletion_excludes_root_and_nested_targets() {
        let root = PathBuf::from("test-root");
        let rows: Vec<_> = [
            (root.clone(), true),
            (root.join("folder"), true),
            (root.join("folder/doc.pdf"), false),
            (root.join("separate.txt"), false),
        ]
        .into_iter()
        .map(|(path, is_dir)| Row {
            path,
            is_dir,
            name: String::new(),
            size: 50,
            files: 1,
            depth: 0,
            frac: 0.0,
            open: false,
            expandable: false,
            hit: false,
        })
        .collect();
        let mut selection = Selection::default();
        selection.click(&rows, 0, egui::Modifiers::NONE);
        selection.click(&rows, 2, egui::Modifiers::SHIFT);
        selection.click(&rows, 3, egui::Modifiers::CTRL);
        assert_eq!(selection.len(), 4);
        let targets = deletion_targets(&rows, &selection, &root);
        assert_eq!(
            targets
                .iter()
                .map(|item| item.path.as_path())
                .collect::<Vec<_>>(),
            [&rows[1].path, &rows[3].path]
        );
        selection.click(&rows, 3, egui::Modifiers::CTRL);
        assert!(!selection.contains(&rows[3].path));
    }
}
