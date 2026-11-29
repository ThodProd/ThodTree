use eframe::egui::{
    vec2, Button, Color32, Painter, Pos2, Rect, Response, Stroke, Ui, WidgetInfo, WidgetType,
};

#[derive(Clone, Copy)]
pub(super) enum Icon {
    Folder,
    File,
    Drive,
    Go,
    Refresh,
    Stop,
    Search,
    Close,
    Settings,
    Back,
    Expand(bool),
    Sort(bool),
}

pub(super) fn button(
    ui: &mut Ui,
    icon: Icon,
    label: &str,
    enabled: bool,
    primary: bool,
) -> Response {
    let mut button = Button::new("").min_size(vec2(36.0, 36.0));
    if primary {
        button = button.fill(ui.visuals().selection.bg_fill);
    }
    let response = ui.add_enabled(enabled, button);
    response.widget_info(|| WidgetInfo::labeled(WidgetType::Button, enabled, label));
    let color = if !enabled {
        ui.visuals().weak_text_color().gamma_multiply(0.45)
    } else if primary {
        ui.visuals().hyperlink_color
    } else {
        ui.style().interact(&response).fg_stroke.color
    };
    draw(ui.painter(), icon, response.rect.center(), color);
    response.on_hover_text(label)
}

pub(super) fn draw(p: &Painter, icon: Icon, center: Pos2, color: Color32) {
    let stroke = Stroke::new(1.5_f32, color);
    let at = |x, y| center + vec2(x, y);
    let line = |points: &[(f32, f32)]| {
        p.add(eframe::egui::Shape::line(
            points.iter().map(|&(x, y)| at(x, y)).collect(),
            stroke,
        ));
    };
    let rect = |x, y, w, h| Rect::from_min_size(at(x, y), vec2(w, h));
    match icon {
        Icon::Folder => line(&[
            (-7., 6.),
            (-7., -6.),
            (-2., -6.),
            (0., -3.),
            (7., -3.),
            (7., 6.),
            (-7., 6.),
        ]),
        Icon::File => {
            line(&[
                (-5., -8.),
                (2., -8.),
                (6., -4.),
                (6., 8.),
                (-5., 8.),
                (-5., -8.),
            ]);
            line(&[(2., -8.), (2., -4.), (6., -4.)]);
        }
        Icon::Drive => {
            p.rect_stroke(rect(-8., 0., 16., 6.), 2.0, stroke);
            line(&[(-8., 1.), (-6., -6.), (6., -6.), (8., 1.)]);
            p.circle_filled(at(4., 3.), 1.0, color);
        }
        Icon::Go | Icon::Back => {
            let sign = if matches!(icon, Icon::Back) { -1. } else { 1. };
            line(&[(-7. * sign, 0.), (7. * sign, 0.)]);
            line(&[(2. * sign, -5.), (7. * sign, 0.), (2. * sign, 5.)]);
        }
        Icon::Refresh => {
            let mut points: Vec<_> = (0..=24)
                .map(|i| {
                    let angle = (20.0_f32 + i as f32 * 12.5).to_radians();
                    (7. * angle.cos(), 7. * angle.sin())
                })
                .collect();
            points.push((8., -2.));
            line(&points);
            line(&[(8., -7.), (8., -2.), (3., -2.)]);
        }
        Icon::Stop => {
            p.rect_stroke(rect(-5.5, -5.5, 11., 11.), 2.0, stroke);
        }
        Icon::Search => {
            p.circle_stroke(at(-2., -2.), 4.8, stroke);
            line(&[(1.5, 1.5), (6., 6.)]);
        }
        Icon::Close => {
            line(&[(-5., -5.), (5., 5.)]);
            line(&[(-5., 5.), (5., -5.)]);
        }
        Icon::Settings => {
            p.circle_stroke(center, 2.5, stroke);
            let mut gear: Vec<_> = (0..32)
                .map(|i| {
                    let angle = (i as f32 * std::f32::consts::TAU) / 32.;
                    let radius = if matches!(i % 4, 1 | 2) { 8.5 } else { 6.5 };
                    (radius * angle.cos(), radius * angle.sin())
                })
                .collect();
            gear.push(gear[0]);
            line(&gear);
        }
        Icon::Expand(true) => line(&[(-4., -2.), (0., 2.), (4., -2.)]),
        Icon::Expand(false) => line(&[(-2., -4.), (2., 0.), (-2., 4.)]),
        Icon::Sort(ascending) => {
            let direction = if ascending { 1. } else { -1. };
            line(&[
                (-3., 1.5 * direction),
                (0., -1.5 * direction),
                (3., 1.5 * direction),
            ]);
        }
    }
}
