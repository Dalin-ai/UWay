use egui::{Color32, FontFamily, FontId, Pos2, Rect, Sense, Stroke, Vec2};

pub const ORIGIN_Y: f32 = 92.; // Preserve the canvas coordinates of earlier maps.
pub const SURFACE: Color32 = Color32::from_rgb(32, 41, 53);
pub const BLUE: Color32 = Color32::from_rgb(62, 132, 255);

pub fn heading(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("UWay Bold".into()))
}

pub fn fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let regular = FontFamily::Proportional;
    let bold = heading(20.).family;
    let mut headings = defs.families[&regular].clone();
    if let Some(root) = std::env::var_os("WINDIR") {
        let dir = std::path::PathBuf::from(root).join("Fonts");
        for (file, family) in [
            ("segoeui.ttf", defs.families.get_mut(&regular).unwrap()),
            ("segoeuib.ttf", &mut headings),
        ] {
            if let Ok(bytes) = std::fs::read(dir.join(file)) {
                defs.font_data
                    .insert(file.into(), egui::FontData::from_owned(bytes).into());
                family.insert(0, file.into());
            }
        }
    }
    defs.families.insert(bold, headings);
    ctx.set_fonts(defs);
}

pub fn brand(ctx: &egui::Context) {
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Middle,
        egui::Id::new("brand"),
    ));
    let origin = ctx.content_rect().right_top() + Vec2::new(-116., 19.);
    let p = |x, y| origin + Vec2::new(x, y) * 0.7;
    let ribbon = |points, color| {
        painter.add(egui::Shape::convex_polygon(points, color, Stroke::NONE));
    };
    ribbon(
        vec![
            p(0., 10.),
            p(2., 7.),
            p(6., 6.),
            p(11., 9.),
            p(11., 21.),
            p(18., 31.),
            p(15., 35.),
            p(4., 29.),
            p(0., 24.),
        ],
        Color32::from_rgb(184, 143, 247),
    );
    ribbon(
        vec![
            p(11., 21.),
            p(19., 24.),
            p(25., 21.),
            p(32., 26.),
            p(21., 34.),
            p(16., 35.),
        ],
        Color32::from_rgb(134, 148, 253),
    );
    ribbon(
        vec![
            p(24., 7.),
            p(34., 1.),
            p(35., 2.),
            p(35., 22.),
            p(33., 27.),
            p(27., 31.),
            p(19., 35.),
            p(23., 23.),
        ],
        BLUE,
    );
    painter.text(
        p(46., 17.),
        egui::Align2::LEFT_CENTER,
        "UWay",
        heading(21.),
        Color32::WHITE,
    );
}

pub const MENU_HEIGHT: f32 = 28.;
pub const MENU_FONT: f32 = 15.;

// A shared cap height keeps words with descenders on the same baseline.
fn cap_center(ui: &egui::Ui) -> f32 {
    ui.painter()
        .layout_no_wrap("Н".into(), FontId::proportional(MENU_FONT), Color32::WHITE)
        .mesh_bounds
        .center()
        .y
}

pub fn menu(ui: &mut egui::Ui, label: &str, items: impl FnOnce(&mut egui::Ui)) {
    const PADDING: f32 = 7.;
    const GAP: f32 = 8.;
    const ARROW: f32 = 8.;
    let ink = Color32::from_rgb(236, 241, 248);
    let text = ui
        .painter()
        .layout_no_wrap(label.to_owned(), FontId::proportional(MENU_FONT), ink);
    let width = text.mesh_bounds.width() + GAP + ARROW;
    let button = egui::Button::new("").min_size(Vec2::new(width + 2. * PADDING, MENU_HEIGHT));
    let (response, _) = egui::containers::menu::MenuButton::from_button(button).ui(ui, items);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let mid = response.rect.center();
    let left = mid.x - width * 0.5;
    let pos = Pos2::new(left - text.mesh_bounds.left(), mid.y - cap_center(ui));
    ui.painter().galley(pos, text, ink);
    let center = Pos2::new(mid.x + (width - ARROW) * 0.5, mid.y);
    ui.painter().add(egui::Shape::line(
        vec![
            center + Vec2::new(-4., -2.),
            center + Vec2::new(0., 2.),
            center + Vec2::new(4., -2.),
        ],
        Stroke::new(1.4_f32, ink),
    ));
}

pub fn dots_label(ui: &mut egui::Ui) {
    let ink = Color32::from_rgb(236, 241, 248);
    let text = ui.painter().layout_no_wrap(
        super::tr("Точки", "Dots").into(),
        FontId::proportional(MENU_FONT),
        ink,
    );
    let (rect, _) = ui.allocate_exact_size(
        Vec2::new(text.mesh_bounds.width(), MENU_HEIGHT),
        Sense::hover(),
    );
    ui.painter().galley(
        rect.center() - Vec2::new(text.mesh_bounds.center().x, cap_center(ui)),
        text,
        ink,
    );
}

pub fn zoom_panel(ui: &mut egui::Ui, zoom: f32) -> Option<f32> {
    let (pill, _) = ui.allocate_exact_size(Vec2::new(112., 38.), Sense::hover());
    ui.painter().rect_filled(pill, 19., SURFACE);
    ui.painter().text(
        pill.center(),
        egui::Align2::CENTER_CENTER,
        format!("{:.0} %", zoom * 100.),
        FontId::proportional(14.),
        Color32::WHITE,
    );
    let mut result = None;
    for side in [-1., 1.] {
        let center = pill.center() + Vec2::new(side * 38., 0.);
        let button = ui.interact(
            Rect::from_center_size(center, Vec2::splat(30.)),
            ui.id().with(side > 0.),
            Sense::click(),
        );
        if button.clicked() {
            result = Some((zoom * 1.15_f32.powf(side)).clamp(0.25, 2.8));
        }
        let stroke = Stroke::new(
            1.6_f32,
            if button.hovered() {
                super::ACCENT
            } else {
                Color32::WHITE
            },
        );
        let line = |v| ui.painter().line_segment([center - v, center + v], stroke);
        line(Vec2::new(6., 0.));
        if side > 0. {
            line(Vec2::new(0., 6.));
        }
    }
    result
}

pub struct CardLayout {
    pub title: Rect,
    pub title_size: f32,
    pub description: Option<Rect>,
    pub status: Pos2,
    pub status_scale: f32,
}
impl CardLayout {
    // Keep wrapping and alignment in map units, before any screen rounding.
    pub fn new(w: f32, h: f32) -> Self {
        let unit = (h / 80.).min(w / 112.).clamp(0.4, 1.);
        let status = Pos2::new(9. * unit, h - 28. * unit);
        let padding = (w * 0.06).clamp(8., 20.);
        let title_size = (w * 0.112).clamp(17., 24.).min(h * 0.30);
        let title_height = title_size * 1.45;
        let title_y = if h > 128. {
            36.
        } else {
            (h * 0.43 - title_height * 0.5).max(0.)
        };
        let title = Rect::from_min_size(
            Pos2::new(padding, title_y),
            Vec2::new(w - 2. * padding, title_height),
        );
        let body = Rect::from_min_max(
            Pos2::new(title.left(), title.bottom() + 4.),
            Pos2::new(title.right(), status.y - 6. * unit),
        );
        let description = (w >= 112. && h > 128. && body.height() >= 22.).then_some(body);
        Self {
            title,
            title_size,
            description,
            status,
            status_scale: unit,
        }
    }

    pub fn fit_heading(&mut self, painter: &egui::Painter, h: f32, text: &str) {
        if h <= 128. {
            return;
        }
        let width = self.title.width();
        let measured = painter.layout_no_wrap(text.into(), heading(32.), Color32::WHITE);
        let fit = 32. * (width - 4.) / measured.size().x.max(1.);
        self.title_size = (h * 0.27)
            .min(width * 0.11)
            .min(fit)
            .min(88.)
            .floor()
            .max(self.title_size);
        self.title = Rect::from_center_size(
            Pos2::new(self.title.center().x, h * 0.5),
            Vec2::new(width, self.title_size * 1.45),
        );
        self.description = self.description.and_then(|mut body| {
            body.min.y = self.title.bottom() + 4.;
            (body.height() >= 22.).then_some(body)
        });
    }
}

// Measure distance from the painted arc or straight side in screen points.
pub fn resize_edges(rect: Rect, radius: f32, pos: Pos2) -> (bool, bool, bool, bool) {
    let d = pos - rect.center();
    let q = d.abs() - rect.size() * 0.5 + Vec2::splat(radius);
    let distance = q.max(Vec2::ZERO).length() + q.x.max(q.y).min(0.) - radius;
    if distance.abs() > 5. {
        return (false, false, false, false);
    }
    let x = q.x >= -5.;
    let y = q.y >= -5.;
    (x && d.x < 0., x && d.x >= 0., y && d.y < 0., y && d.y >= 0.)
}

// Keep wrapping, widths and anchors in map units. Rasterize each row at the
// actual display size so zoom never enlarges a bitmap from the font atlas.
pub fn scaled_text(
    painter: &egui::Painter,
    pos: Pos2,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
    scale: f32,
) {
    if galley.is_empty() {
        return;
    }
    if scale == 1. {
        painter.galley(pos, galley, color);
        return;
    }
    painter.galley(pos, rasterized(painter, galley, color, scale), color);
}

pub(super) fn rasterized(
    painter: &egui::Painter,
    galley: std::sync::Arc<egui::Galley>,
    color: Color32,
    scale: f32,
) -> std::sync::Arc<egui::Galley> {
    use std::sync::Arc;
    let mut font = galley.job.sections[0].format.font_id.clone();
    font.size *= scale;
    let mut layout = galley;
    let out = Arc::make_mut(&mut layout);
    out.rect = scale * out.rect;
    out.mesh_bounds = Rect::NOTHING;
    out.num_vertices = 0;
    out.num_indices = 0;
    for row in &mut out.rows {
        row.pos *= scale;
        let native = painter.layout_no_wrap(row.text(), font.clone(), color);
        let width = row.size.x * scale;
        let height = row.size.y * scale;
        if let Some(first) = native.rows.first() {
            row.row = first.row.clone();
            let content = Arc::make_mut(&mut row.row);
            content.size = Vec2::new(width, height);
            let visuals = &content.visuals;
            out.num_vertices += visuals.mesh.vertices.len();
            out.num_indices += visuals.mesh.indices.len();
            out.mesh_bounds |= visuals.mesh_bounds.translate(row.pos.to_vec2());
        }
    }
    layout
}
