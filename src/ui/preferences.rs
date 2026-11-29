use super::theme::weight;
use super::App;
use crate::{settings::Theme, shell};
use eframe::egui::{self, vec2, Align, Layout, RichText, Ui};

impl App {
    pub(super) fn settings_page(&mut self, ui: &mut Ui) {
        ui.vertical_centered(|ui| {
            ui.allocate_ui_with_layout(
                vec2(ui.available_width().min(760.0), 0.0),
                Layout::top_down(Align::Min),
                |ui| {
                    ui.label(weight("Настройки", 26.0));
                    ui.add_space(18.0);
                    let mut preferences = self.preferences;
                    preference_row(
                        ui,
                        "Тема",
                        "Применяется ко всему окну",
                        |ui| {
                            egui::ComboBox::from_id_salt("theme")
                                .width(136.0)
                                .selected_text(theme_label(preferences.theme))
                                .show_ui(ui, |ui| {
                                    for theme in [Theme::System, Theme::Light, Theme::Dark] {
                                        ui.selectable_value(
                                            &mut preferences.theme,
                                            theme,
                                            theme_label(theme),
                                        );
                                    }
                                });
                        },
                    );
                    preference_row(
                        ui,
                        "Только папки",
                        "Скрывает файлы в дереве и результатах поиска",
                        |ui| {
                            setting_checkbox(ui, &mut preferences.only_dirs, "Только папки");
                        },
                    );
                    let mut registered = self.registered;
                    preference_row(
                        ui,
                        "Меню Проводника",
                        "Добавляет команду «Просмотреть дерево весов»",
                        |ui| {
                            setting_checkbox(ui, &mut registered, "Меню Проводника");
                        },
                    );

                    if preferences != self.preferences {
                        match preferences.save() {
                            Ok(()) => {
                                self.dirty |= preferences.only_dirs != self.preferences.only_dirs;
                                self.preferences = preferences;
                                ui.ctx().set_theme(preferences.theme);
                            }
                            Err(error) => {
                                self.status = format!("Ошибка сохранения настроек: {error}")
                            }
                        }
                    }
                    if registered != self.registered {
                        if let Err(error) = shell::set_enabled(registered) {
                            self.status = format!("Ошибка настройки меню Проводника: {error}");
                        }
                        self.registered = shell::is_registered();
                    }
                },
            );
        });
    }
}

fn preference_row(ui: &mut Ui, label: &str, detail: &str, control: impl FnOnce(&mut Ui)) {
    ui.separator();
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.vertical(|ui| {
            ui.label(weight(label, 15.0));
            ui.label(RichText::new(detail).size(13.0).weak());
        });
        ui.with_layout(Layout::right_to_left(Align::Center), control);
    });
    ui.add_space(12.0);
}

fn setting_checkbox(ui: &mut Ui, value: &mut bool, label: &str) {
    let response = ui.checkbox(value, "");
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Checkbox, true, *value, label)
    });
}

fn theme_label(theme: Theme) -> &'static str {
    match theme {
        Theme::System => "Как в Windows",
        Theme::Light => "Светлая",
        Theme::Dark => "Тёмная",
    }
}
