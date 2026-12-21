use egui::{Color32, Painter, Pos2, Rect, Response, Sense, Stroke, Ui, Vec2};

pub const ACCENT: Color32 = Color32::from_rgb(112, 175, 255);
pub const BORDER: Color32 = Color32::from_rgb(56, 65, 80);
pub const PRIMARY: Color32 = Color32::from_rgb(53, 121, 238);

pub enum Icon {
    Book,
    Expand,
    Card,
    Lines(Color32),
}

impl Icon {
    pub fn paint(&self, painter: &Painter, center: Pos2, size: f32, ink: Color32) {
        let scale = size / 24.0;
        let p = |x, y| center + Vec2::new(x, y) * scale;
        let stroke = Stroke::new((1.9 * scale).max(0.9), ink);
        match self {
            Self::Book => {
                for side in [-1., 1.] {
                    let page = |i: usize, y: f32| {
                        let t = i as f32 / 10.;
                        p(side * (1. + 10. * t), y - 7. * t * (1. - t))
                    };
                    let mut mesh = egui::Mesh::default();
                    for i in 0..=10 {
                        mesh.colored_vertex(page(i, -6.), ink);
                        mesh.colored_vertex(page(i, 8.), ink);
                        if i > 0 {
                            let n = 2 * i as u32;
                            mesh.add_triangle(n - 2, n - 1, n);
                            mesh.add_triangle(n, n - 1, n + 1);
                        }
                    }
                    painter.add(mesh);
                }
            }
            Self::Expand => {
                let bold = Stroke::new(3.2 * scale, ink);
                painter.line_segment([p(-6., 6.), p(6., -6.)], bold);
                painter.add(egui::Shape::line(
                    vec![p(-4., -6.), p(6., -6.), p(6., 4.)],
                    bold,
                ));
            }
            Self::Card => {
                painter.rect_stroke(
                    Rect::from_min_max(p(-10., -9.), p(9., 6.)),
                    4.,
                    stroke,
                    egui::StrokeKind::Middle,
                );
                painter.circle_filled(p(6., 6.), 5. * scale, PRIMARY);
                painter.line_segment([p(2., 6.), p(10., 6.)], stroke);
                painter.line_segment([p(6., 2.), p(6., 10.)], stroke);
            }
            Self::Lines(active) => {
                for (x, y, color) in [
                    (-2., -3., Color32::from_rgb(193, 140, 251)),
                    (2., 8., *active),
                ] {
                    let a = p(x - 9., y);
                    let b = p(x + 9., y - 6.);
                    let curve = egui::epaint::CubicBezierShape::from_points_stroke(
                        [a, p(x + 3., y), p(x - 3., y - 6.), b],
                        false,
                        Color32::TRANSPARENT,
                        Stroke::new(1.8 * scale, color),
                    );
                    painter.add(curve);
                    painter.circle_filled(
                        a,
                        2.8 * scale,
                        if y > 0. {
                            Color32::from_rgb(255, 191, 67)
                        } else {
                            color
                        },
                    );
                    painter.circle_filled(b, 2.8 * scale, color);
                }
            }
        }
    }

    pub fn on_card(self, painter: &Painter, response: &Response, label: &str) {
        let rect = response.rect;
        let ink = if response.hovered() {
            painter.rect_filled(rect, 5., Color32::from_rgb(47, 65, 89));
            ACCENT
        } else {
            Color32::from_rgb(247, 243, 234)
        };
        self.paint(painter, rect.center(), rect.width() * 0.94, ink);
        response
            .clone()
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label);
    }

    pub fn button(self, ui: &mut Ui, label: &str) -> Response {
        let size = if matches!(self, Self::Card) { 62. } else { 48. };
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(size), Sense::click());
        response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        let fill = match self {
            Self::Card if response.hovered() => Color32::from_rgb(52, 125, 232),
            Self::Card => PRIMARY,
            _ => ui.style().interact(&response).weak_bg_fill,
        };
        ui.painter().rect_filled(rect, size / 2., fill);
        self.paint(ui.painter(), rect.center(), size * 0.52, Color32::WHITE);
        response
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text(label)
    }
}
