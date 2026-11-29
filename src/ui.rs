mod icons;
mod preferences;
mod state;
mod theme;
mod tree;

use crate::{scan::Node, settings, shell, worker};
use eframe::egui::{
    self, vec2, Align, Align2, Button, Color32, Context, Key, Layout, RichText, Sense, TextEdit, Ui,
};
use icons::{button, draw, Icon};
use state::{fmt_num, fmt_size};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::Instant;
use theme::weight;

const RED: Color32 = Color32::from_rgb(193, 67, 78);

// ───────────────────────── сообщения из фоновых потоков ─────────────────────────

enum Msg {
    Deleted {
        path: PathBuf,
        res: Result<(), String>,
    },
}

struct Scanning {
    job: worker::Job,
    target: PathBuf,
    is_root: bool,
}

struct PendingDelete {
    path: PathBuf,
    is_dir: bool,
    size: u64,
    files: u64,
    permanent: bool,
}

// ───────────────────────── плоская строка таблицы ─────────────────────────

struct Row {
    path: PathBuf,
    name: String,
    size: u64,
    files: u64,
    is_dir: bool,
    depth: usize,
    frac: f32, // доля от родителя
    open: bool,
    expandable: bool,
    hit: bool, // совпадение с поиском
}

enum Action {
    Toggle(PathBuf),
    Select(PathBuf),
    Delete(PathBuf, bool),
    OpenLoc(PathBuf),
    Open(PathBuf),
    Rescan(PathBuf),
    Copy(PathBuf),
}

// ───────────────────────── приложение ─────────────────────────

pub(super) struct App {
    root: Option<Node>,
    root_path: PathBuf,
    path_input: String,
    expanded: HashSet<PathBuf>,
    rows: Vec<Row>,
    dirty: bool,
    selected: Option<PathBuf>,

    search: String,
    search_seen: String,
    search_changed: Instant,
    search_pending: bool,
    preferences: settings::Preferences,
    settings_open: bool,
    focus_search: bool,

    scanning: Option<Scanning>,
    scan_secs: f32,
    tx: mpsc::Sender<Msg>,
    rx: mpsc::Receiver<Msg>,

    pending_delete: Option<PendingDelete>,
    deleting: bool,
    status: String,
    registered: bool,
    drives: Vec<String>,
}

impl eframe::App for App {
    fn update(&mut self, ctx: &Context, _frame: &mut eframe::Frame) {
        self.update_state(ctx);
        self.top_panel(ctx);
        self.bottom_panel(ctx);
        self.central(ctx);
        self.delete_dialog(ctx);
    }
}

impl App {
    fn top_panel(&mut self, ctx: &Context) {
        egui::TopBottomPanel::top("toolbar")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(ctx.style().visuals.window_fill)
                    .inner_margin(egui::Margin::symmetric(24.0, 12.0)),
            )
            .show(ctx, |ui| {
                if self.pending_delete.is_some() {
                    ui.disable();
                }
                if self.settings_open {
                    ui.horizontal(|ui| {
                        if button(ui, Icon::Back, "Назад к дереву · Esc", true, false).clicked()
                        {
                            self.settings_open = false;
                        }
                        ui.label(weight("ThodTree", 15.0));
                    });
                    return;
                }
                self.path_bar(ui);
            });
    }

    fn path_bar(&mut self, ui: &mut Ui) {
        let busy = self.busy();
        let direct = self.drives.len().min(2);
        let overflow = self.drives.len() > direct;
        let button_count = 3 + direct + usize::from(overflow);
        ui.horizontal(|ui| {
            let path_width = ui.available_width()
                - (button_count as f32 * 36.0 + direct as f32 * 8.0)
                - (button_count as f32 * ui.spacing().item_spacing.x);
            if button(ui, Icon::Folder, "Выбрать папку", !busy, false).clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_folder() {
                    self.path_input = path.display().to_string();
                    self.start_scan(path, true);
                }
            }
            let edit = ui.add_enabled(
                !busy,
                TextEdit::singleline(&mut self.path_input)
                    .margin(egui::Margin::symmetric(10.0, 8.0))
                    .desired_width((path_width - 20.0).max(100.0))
                    .min_size(vec2(0.0, 36.0))
                    .hint_text("Введите путь к папке"),
            );
            let enter = edit.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter));
            let valid = !self.path_input.trim().is_empty();
            if button(
                ui,
                Icon::Go,
                "Сканировать путь · Enter",
                !busy && valid,
                true,
            )
            .clicked()
                || (enter && !busy && valid)
            {
                let value = self.path_input.trim().trim_matches('"');
                let path = self
                    .drives
                    .iter()
                    .find(|drive| drive_label(drive).eq_ignore_ascii_case(value))
                    .map_or_else(|| PathBuf::from(value), PathBuf::from);
                self.start_scan(path, true);
            }

            let mut target = None;
            for drive in self.drives.iter().take(direct) {
                let chip = Button::new(drive_label(drive))
                    .min_size(vec2(44.0, 36.0))
                    .selected(self.root_path.as_path() == std::path::Path::new(drive));
                if ui
                    .add_enabled(!busy, chip)
                    .on_hover_text(format!("Сканировать {drive}"))
                    .clicked()
                {
                    target = Some(drive.clone());
                }
            }
            if overflow {
                let more = button(ui, Icon::Drive, "Другие диски", !busy, false);
                let popup = ui.make_persistent_id("other-drives");
                if more.clicked() {
                    ui.memory_mut(|memory| memory.toggle_popup(popup));
                }
                egui::popup_below_widget(
                    ui,
                    popup,
                    &more,
                    egui::PopupCloseBehavior::CloseOnClickOutside,
                    |ui| {
                        ui.set_min_width(112.0);
                        for drive in self.drives.iter().skip(direct) {
                            if ui
                                .selectable_label(
                                    self.root_path.as_path() == std::path::Path::new(drive),
                                    drive_label(drive),
                                )
                                .clicked()
                            {
                                target = Some(drive.clone());
                                ui.memory_mut(|memory| memory.close_popup());
                            }
                        }
                    },
                );
            }
            if let Some(drive) = target {
                self.path_input.clone_from(&drive);
                self.start_scan(PathBuf::from(drive), true);
            }
            if button(ui, Icon::Settings, "Настройки", true, false).clicked() {
                self.registered = shell::is_registered();
                self.settings_open = true;
            }
        });
    }

    fn bottom_panel(&mut self, ctx: &Context) {
        egui::TopBottomPanel::bottom("status")
            .frame(
                egui::Frame::side_top_panel(&ctx.style())
                    .fill(ctx.style().visuals.window_fill)
                    .inner_margin(egui::Margin::symmetric(24.0, 8.0)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(20.0);
                    if let Some(scan) = &self.scanning {
                        let (counts, elapsed) = scan.job.progress();
                        ui.spinner();
                        ui.label(format!(
                            "Сканирование · Файлов {} · папок {} · {} · {:.1} с",
                            fmt_num(counts.files),
                            fmt_num(counts.dirs),
                            fmt_size(counts.bytes),
                            elapsed.as_secs_f32()
                        ));
                    } else if self.deleting {
                        ui.spinner();
                        ui.label("Удаление…");
                    } else if !self.status.is_empty() {
                        let color = if self.status.starts_with("Ошибка") {
                            RED
                        } else {
                            ui.visuals().text_color()
                        };
                        ui.add(
                            egui::Label::new(RichText::new(&self.status).color(color)).truncate(),
                        )
                        .on_hover_text(&self.status);
                    } else if let Some(selected) = &self.selected {
                        let path = selected.display().to_string();
                        ui.add(egui::Label::new(RichText::new(&path).weak().size(12.0)).truncate())
                            .on_hover_text(path);
                    } else if self.root.is_some() {
                        ui.label(
                            RichText::new(format!("Сканирование заняло {:.1} с", self.scan_secs))
                                .weak()
                                .size(12.0),
                        );
                    }
                });
            });
    }

    fn central(&mut self, ctx: &Context) {
        egui::CentralPanel::default()
            .frame(egui::Frame::central_panel(&ctx.style()).inner_margin(24.0))
            .show(ctx, |ui| {
                if self.pending_delete.is_some() {
                    ui.disable();
                }
                if self.settings_open {
                    self.settings_page(ui);
                    return;
                }
                self.tree_header(ui);
                ui.add_space(16.0);
                match (&self.root, self.rows.is_empty()) {
                    (None, _) => self.empty(ui),
                    (Some(_), true) => {
                        ui.label("Совпадений нет");
                    }
                    (Some(_), false) => self.table(ui, ctx),
                }
            });
    }

    fn tree_header(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui| {
            ui.vertical(|ui| {
                ui.label(weight("Размеры папок", 26.0));
                if let Some(root) = &self.root {
                    ui.label(
                        RichText::new(format!(
                            "{}  ·  Файлов {}",
                            fmt_size(root.size),
                            fmt_num(root.files)
                        ))
                        .weak(),
                    );
                }
            });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.scanning.is_some() {
                    if button(ui, Icon::Stop, "Отменить сканирование", true, false).clicked()
                    {
                        self.scanning = None;
                        self.status = "Сканирование отменено".into();
                    }
                } else if button(
                    ui,
                    Icon::Refresh,
                    "Пересканировать · F5",
                    !self.busy() && self.root.is_some(),
                    false,
                )
                .clicked()
                {
                    self.start_scan(self.root_path.clone(), true);
                }
                let search_width = ui.available_width().min(280.0);
                ui.allocate_ui_with_layout(
                    vec2(search_width, 36.0),
                    Layout::left_to_right(Align::Center),
                    |ui| {
                        let frame = egui::Frame::none()
                            .fill(ui.visuals().extreme_bg_color)
                            .stroke(ui.visuals().widgets.inactive.bg_stroke)
                            .rounding(8.0)
                            .inner_margin(egui::Margin::symmetric(8.0, 0.0));
                        frame.show(ui, |ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            let (rect, _) =
                                ui.allocate_exact_size(vec2(20.0, 34.0), Sense::hover());
                            draw(
                                ui.painter(),
                                Icon::Search,
                                rect.center(),
                                ui.visuals().weak_text_color(),
                            );
                            let has_query = !self.search.is_empty();
                            let edit = ui.add(
                                TextEdit::singleline(&mut self.search)
                                    .frame(false)
                                    .desired_width(
                                        (search_width - 48.0 - if has_query { 24.0 } else { 0.0 })
                                            .max(40.0),
                                    )
                                    .hint_text("Поиск по имени"),
                            );
                            if self.focus_search {
                                edit.request_focus();
                                self.focus_search = false;
                            }
                            if edit.has_focus() {
                                ui.painter().rect_stroke(
                                    ui.max_rect().expand2(vec2(8.0, 0.0)),
                                    8.0,
                                    ui.visuals().selection.stroke,
                                );
                            }
                            if has_query {
                                let clear =
                                    ui.add(Button::new("").frame(false).min_size(vec2(20.0, 26.0)));
                                clear.widget_info(|| {
                                    egui::WidgetInfo::labeled(
                                        egui::WidgetType::Button,
                                        true,
                                        "Очистить поиск",
                                    )
                                });
                                draw(
                                    ui.painter(),
                                    Icon::Close,
                                    clear.rect.center(),
                                    ui.style().interact(&clear).fg_stroke.color,
                                );
                                if clear.on_hover_text("Очистить поиск").clicked() {
                                    self.search.clear();
                                    edit.request_focus();
                                }
                            }
                        });
                    },
                );
            });
        });
    }

    fn empty(&self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.add_space((ui.available_height() * 0.25).min(140.0));
            let (badge, _) = ui.allocate_exact_size(vec2(54.0, 54.0), Sense::hover());
            ui.painter()
                .rect_filled(badge, 14.0, ui.visuals().selection.bg_fill);
            draw(
                ui.painter(),
                Icon::Folder,
                badge.center(),
                ui.visuals().hyperlink_color,
            );
            ui.add_space(12.0);
            if self.scanning.is_some() {
                ui.label(weight("Сканирование папки", 18.0));
            } else {
                ui.label(weight("Выберите папку или диск", 18.0));
                ui.label(RichText::new("Можно перетащить папку в окно").weak());
            }
        });
    }

    fn delete_dialog(&mut self, ctx: &Context) {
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

fn drive_label(drive: &str) -> &str {
    drive.trim_end_matches('\\')
}
