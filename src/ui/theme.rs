use crate::settings::Theme;
use eframe::egui::{self, vec2, Color32, Context, FontId, RichText, Stroke};

pub(super) fn weight(text: &str, size: f32) -> RichText {
    RichText::new(text).font(FontId::new(
        size,
        egui::FontFamily::Name("Inter Semibold".into()),
    ))
}

pub(crate) fn configure(ctx: &Context, theme: Theme) {
    let mut fonts = egui::FontDefinitions::default();
    fonts.font_data.insert(
        "Inter".into(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Inter-Regular.otf")),
    );
    fonts.font_data.insert(
        "Inter Semibold".into(),
        egui::FontData::from_static(include_bytes!("../../assets/fonts/Inter-SemiBold.otf")),
    );
    if let Some(proportional) = fonts.families.get_mut(&egui::FontFamily::Proportional) {
        proportional.insert(0, "Inter".into());
        let mut headings = proportional.clone();
        headings.insert(0, "Inter Semibold".into());
        fonts
            .families
            .insert(egui::FontFamily::Name("Inter Semibold".into()), headings);
    }
    ctx.set_fonts(fonts);
    ctx.set_visuals_of(egui::Theme::Light, visuals(false));
    ctx.set_visuals_of(egui::Theme::Dark, visuals(true));
    ctx.all_styles_mut(|style| {
        style.spacing.item_spacing = vec2(8.0, 4.0);
        style.spacing.button_padding = vec2(10.0, 6.0);
        style
            .text_styles
            .insert(egui::TextStyle::Body, FontId::proportional(14.0));
        style
            .text_styles
            .insert(egui::TextStyle::Button, FontId::proportional(14.0));
    });
    ctx.set_theme(theme);
}

fn visuals(dark: bool) -> egui::Visuals {
    let rgb = Color32::from_rgb;
    let (mut style, panel, toolbar, surface, text, muted, line, accent, hovered, selection) =
        if dark {
            (
                egui::Visuals::dark(),
                rgb(25, 27, 32),
                rgb(29, 31, 37),
                rgb(33, 36, 43),
                rgb(237, 239, 245),
                rgb(163, 171, 188),
                rgb(48, 54, 65),
                rgb(137, 177, 255),
                rgb(44, 50, 62),
                rgb(38, 54, 83),
            )
        } else {
            (
                egui::Visuals::light(),
                Color32::WHITE,
                rgb(251, 252, 254),
                rgb(243, 246, 251),
                rgb(31, 42, 61),
                rgb(84, 99, 124),
                rgb(224, 231, 241),
                rgb(47, 99, 201),
                rgb(232, 239, 250),
                rgb(231, 240, 255),
            )
        };
    style.panel_fill = panel;
    style.window_fill = toolbar;
    style.extreme_bg_color = surface;
    style.window_rounding = egui::Rounding::same(12.0);
    style.window_stroke = Stroke::new(1.0_f32, line);
    style.hyperlink_color = accent;
    style.selection.bg_fill = selection;
    style.selection.stroke = Stroke::new(1.0_f32, accent);
    style.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, text);
    style.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, line);
    style.widgets.inactive = egui::style::WidgetVisuals {
        bg_fill: surface,
        weak_bg_fill: toolbar,
        bg_stroke: Stroke::new(1.0_f32, line),
        fg_stroke: Stroke::new(1.5_f32, muted),
        rounding: egui::Rounding::same(8.0),
        expansion: 0.0,
    };
    style.widgets.hovered = egui::style::WidgetVisuals {
        bg_fill: hovered,
        weak_bg_fill: hovered,
        fg_stroke: Stroke::new(1.5_f32, text),
        ..style.widgets.inactive
    };
    style.widgets.active = egui::style::WidgetVisuals {
        bg_fill: selection,
        weak_bg_fill: selection,
        bg_stroke: Stroke::new(1.0_f32, accent),
        fg_stroke: Stroke::new(1.5_f32, text),
        ..style.widgets.inactive
    };
    style
}
