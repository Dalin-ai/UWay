mod features;
mod icons;
mod overview;
use egui::pos2;
use features::{EN, status_text, tr};
mod design;
use crate::{
    geometry::Side,
    geometry::{Bounds, Point},
    layout::{self, LayoutDirection, LayoutOptions},
    model::{Graph, NodeStatus},
    rendering,
    routing::{self, RoutedConnection, RoutingOptions},
};
use eframe::egui::{self, Color32, Pos2, Rect, Sense, Stroke, Vec2};
use icons::{ACCENT, BORDER, Icon, PRIMARY};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::PathBuf,
    time::{Duration, Instant},
};

#[derive(Clone)]
struct ResizeDrag {
    id: u64,
    mode: String,
    start: Pos2,
    original: Bounds,
}

#[derive(Clone)]
struct LineDrag {
    route_index: usize,
    connection: crate::model::Connection,
    segment_index: usize,
    original_points: Vec<Point>,
    start_world: Point,
}

fn shifted_route(points: &[Point], segment_index: usize, delta: f32) -> Vec<Point> {
    let mut shifted = points.to_vec();
    if segment_index + 1 >= shifted.len() {
        return shifted;
    }
    let a = shifted[segment_index];
    let b = shifted[segment_index + 1];
    if (a.y - b.y).abs() < 0.01 {
        shifted[segment_index].y += delta;
        shifted[segment_index + 1].y += delta;
    } else {
        shifted[segment_index].x += delta;
        shifted[segment_index + 1].x += delta;
    }
    shifted
}

fn distance_to_segment(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let ab = b - a;
    let denom = ab.length_sq();
    if denom <= f32::EPSILON {
        return p.distance(a);
    }
    let t = ((p - a).dot(ab) / denom).clamp(0.0, 1.0);
    p.distance(a + ab * t)
}

fn status_badge(
    painter: &egui::Painter,
    origin: Pos2,
    status: NodeStatus,
    z: f32,
    font_size: f32,
) -> Rect {
    let color = status.color();
    let label = painter.layout_no_wrap(
        status_text(status).to_owned(),
        egui::FontId::proportional(font_size),
        Color32::WHITE,
    );
    let rect = Rect::from_min_size(
        origin,
        Vec2::new((label.size().x + 29.) * z, (font_size + 9.) * z),
    );
    painter.rect_filled(rect, rect.height() / 2., color.gamma_multiply(0.19));
    painter.circle_filled(rect.left_center() + Vec2::new(10. * z, 0.), 4. * z, color);
    design::scaled_text(
        painter,
        rect.left_center() + Vec2::new(19., -label.size().y / 2.) * z,
        label,
        Color32::WHITE,
        z,
    );
    rect
}

fn layout_ellipsis(
    painter: &egui::Painter,
    text: &str,
    font: egui::FontId,
    color: Color32,
    max_width: f32,
    max_height: f32,
) -> std::sync::Arc<egui::Galley> {
    let full = painter.layout(text.to_owned(), font.clone(), color, max_width);
    if full.size().y <= max_height {
        return full;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut lo = 0usize;
    let mut hi = chars.len();
    let mut best = painter.layout("…".to_owned(), font.clone(), color, max_width);
    while lo <= hi {
        let mid = (lo + hi) / 2;
        let mut candidate: String = chars[..mid].iter().collect();
        candidate.push('…');
        let galley = painter.layout(candidate, font.clone(), color, max_width);
        if galley.size().y <= max_height {
            best = galley;
            lo = mid + 1;
        } else {
            if mid == 0 {
                break;
            }
            hi = mid - 1;
        }
    }
    best
}

#[derive(Clone, Serialize, Deserialize)]
struct MapTab {
    title: String,
    path: Option<String>,
    graph: Graph,
}

#[derive(Serialize, Deserialize)]
struct MapFile {
    format_version: u32,
    title: String,
    graph: Graph,
}

#[derive(Serialize, Deserialize)]
struct WorkspaceFile {
    #[serde(default)]
    english: bool,
    format_version: u32,
    active_tab: usize,
    tabs: Vec<MapTab>,
}

fn workspace_path() -> PathBuf {
    let base = std::env::var_os("APPDATA")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("LOCALAPPDATA").map(PathBuf::from))
        .unwrap_or_else(|| std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")));
    base.join("UWay").join("workspace.json")
}

pub struct UWayApp {
    graph: Graph,
    routes: Vec<RoutedConnection>,
    routes_dirty: bool,
    selected: Option<u64>,
    connection_start: Option<(u64, Side)>,
    dragging: Option<u64>,
    drag_offset: Vec2,
    pan: Vec2,
    zoom: f32,
    grid_step: f32,
    show_grid: bool,
    parent_pick_for: Option<u64>,
    active_group_id: u64,
    selected_connection: Option<crate::model::Connection>,
    new_group_color: Color32,
    show_palette: bool,
    line_drag: Option<LineDrag>,
    tabs: Vec<MapTab>,
    active_tab: usize,
    workspace_file: PathBuf,
    workspace_dirty: bool,
    last_workspace_save: Instant,
    status_message: String,
    editor_node: Option<u64>,
    editor_title: String,
    editor_description: String,
    last_node_size: Vec2,
    inline_edit: Option<(u64, bool)>,
    pan_drag_active: bool,
    context_create_at: Option<Point>,
    resize_active: Option<ResizeDrag>,
    undo_stack: Vec<Graph>,
    redo_stack: Vec<Graph>,
    previous: Graph,
    tools: features::Tools,
}

impl UWayApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        Self::with_workspace(&cc.egui_ctx, workspace_path())
    }

    fn with_workspace(ctx: &egui::Context, workspace_file: PathBuf) -> Self {
        design::fonts(ctx);
        let mut style = (*ctx.style()).clone();
        for role in [egui::TextStyle::Button, egui::TextStyle::Body] {
            style
                .text_styles
                .insert(role, egui::FontId::proportional(14.));
        }
        style.visuals = egui::Visuals::dark();
        style.visuals.window_fill = Color32::from_rgb(24, 27, 32);
        style.visuals.panel_fill = Color32::from_rgb(19, 21, 25);
        let v = &mut style.visuals;
        v.window_stroke = Stroke::new(1.0_f32, BORDER);
        v.window_corner_radius = 14.into();
        v.menu_corner_radius = 9.into();
        v.extreme_bg_color = Color32::from_rgb(17, 20, 26);
        v.selection.bg_fill = Color32::from_rgb(36, 76, 128);
        v.selection.stroke = Stroke::new(1.5_f32, ACCENT);
        v.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, BORDER);
        v.widgets.noninteractive.fg_stroke.color = Color32::from_rgb(203, 211, 224);
        for (state, fill) in [
            (&mut v.widgets.inactive, Color32::from_rgb(32, 37, 46)),
            (&mut v.widgets.hovered, Color32::from_rgb(45, 57, 75)),
            (&mut v.widgets.active, Color32::from_rgb(39, 67, 102)),
            (&mut v.widgets.open, Color32::from_rgb(39, 67, 102)),
        ] {
            state.bg_fill = fill;
            state.weak_bg_fill = fill;
            state.bg_stroke = Stroke::NONE;
            state.fg_stroke.color = Color32::from_rgb(226, 232, 241);
            state.corner_radius = 6.into();
            state.expansion = 0.0;
        }
        style.spacing.button_padding = Vec2::new(8.0, 4.0);
        style.spacing.menu_margin = 6.into();
        ctx.set_style(style);
        let loaded = fs::read(&workspace_file)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<WorkspaceFile>(&bytes).ok());
        EN.set(loaded.as_ref().is_none_or(|w| w.english));
        let (mut tabs, active_tab) = loaded
            .filter(|w| !w.tabs.is_empty())
            .map(|w| {
                let active = w.active_tab.min(w.tabs.len().saturating_sub(1));
                (w.tabs, active)
            })
            .unwrap_or_else(|| {
                (
                    vec![MapTab {
                        title: tr("Карта 1", "Map 1").into(),
                        path: None,
                        graph: Graph::default(),
                    }],
                    0,
                )
            });
        for tab in &mut tabs {
            if tab.graph.uid.is_empty() {
                tab.graph.uid = features::uid();
            }
        }
        let graph = tabs[active_tab].graph.clone();
        let previous = graph.clone();
        Self {
            graph,
            routes: Vec::new(),
            routes_dirty: true,
            selected: None,
            connection_start: None,
            dragging: None,
            drag_offset: Vec2::ZERO,
            pan: Vec2::ZERO,
            zoom: 1.0,
            grid_step: 32.0,
            show_grid: true,
            parent_pick_for: None,
            active_group_id: 0,
            selected_connection: None,
            new_group_color: Color32::from_rgb(0, 210, 220),
            show_palette: false,
            line_drag: None,
            tabs,
            active_tab,
            workspace_file,
            workspace_dirty: false,
            last_workspace_save: Instant::now(),
            status_message: String::new(),
            editor_node: None,
            editor_title: String::new(),
            editor_description: String::new(),
            last_node_size: Vec2::new(288.0, 128.0),
            inline_edit: None,
            pan_drag_active: false,
            context_create_at: None,
            resize_active: None,
            undo_stack: Vec::new(),
            redo_stack: Vec::new(),
            previous,
            tools: Default::default(),
        }
    }

    fn sync_active_tab(&mut self) {
        let root = self.root_graph();
        if let Some(tab) = self.tabs.get_mut(self.active_tab) {
            tab.graph = root;
        }
    }

    fn save_workspace(&mut self) {
        if self.workspace_file.as_os_str().is_empty() {
            return;
        }
        self.sync_active_tab();
        let data = WorkspaceFile {
            english: EN.get(),
            format_version: 2,
            active_tab: self.active_tab,
            tabs: self.tabs.clone(),
        };
        if let Some(parent) = self.workspace_file.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(bytes) = serde_json::to_vec_pretty(&data) {
            let temp = self.workspace_file.with_extension("json.tmp");
            if fs::write(&temp, bytes).is_ok() {
                self.workspace_dirty = fs::rename(&temp, &self.workspace_file).is_err();
            }
        }
        self.last_workspace_save = Instant::now();
    }

    fn reset_map_view(&mut self) {
        self.workspace_dirty = true;
        self.editor_node = None;
        self.inline_edit = None;
        self.resize_active = None;
        self.tools.rename = None;
        self.tools.overview.reset_view();
        self.tools.multi.clear();
        self.tools.wire = None;
        self.tools.target = None;
        self.tools.caption = None;
        self.tools.area = None;
        self.tools.marquee = None;
        self.undo_stack.clear();
        self.redo_stack.clear();
        self.previous = self.graph.clone();
        self.active_group_id = 0;
        self.routes.clear();
        self.routes_dirty = true;
        self.selected = None;
        self.selected_connection = None;
        self.connection_start = None;
        self.dragging = None;
        self.line_drag = None;
        self.pan = Vec2::ZERO;
        self.zoom = 1.0;
        self.parent_pick_for = None;
    }

    fn new_map_tab(&mut self) {
        self.sync_active_tab();
        let number = self.tabs.len() + 1;
        self.tabs.push(MapTab {
            title: format!("{} {}", tr("Карта", "Map"), number),
            path: None,
            graph: Graph::default(),
        });
        self.active_tab = self.tabs.len() - 1;
        self.tools.stack.clear();
        self.graph = Graph::default();
        self.graph.uid = features::uid();
        self.reset_map_view();
        self.status_message = tr("Создана новая карта", "Map created").into();
        self.save_workspace();
    }

    fn switch_tab(&mut self, index: usize) {
        if index >= self.tabs.len() || index == self.active_tab {
            return;
        }
        self.sync_active_tab();
        self.active_tab = index;
        self.tools.stack.clear();
        self.graph = self.tabs[index].graph.clone();
        self.reset_map_view();
        self.save_workspace();
    }

    fn close_tab(&mut self, index: usize) {
        if self.tabs.len() <= 1 {
            self.new_map_tab();
        }
        self.sync_active_tab();
        if index >= self.tabs.len() {
            return;
        }
        self.tabs.remove(index);
        if index < self.active_tab {
            self.active_tab -= 1;
        } else if index == self.active_tab {
            self.active_tab = self.active_tab.min(self.tabs.len() - 1);
            self.tools.stack.clear();
            self.graph = self.tabs[self.active_tab].graph.clone();
            self.reset_map_view();
        }
        self.save_workspace();
    }

    fn save_map_to(&mut self, path: PathBuf) {
        let title = self.tabs[self.active_tab].title.clone();
        let file = MapFile {
            format_version: 2,
            title: title.clone(),
            graph: self.root_graph(),
        };
        match serde_json::to_vec_pretty(&file)
            .map_err(|e| e.to_string())
            .and_then(|bytes| fs::write(&path, bytes).map_err(|e| e.to_string()))
        {
            Ok(()) => {
                if let Some(tab) = self.tabs.get_mut(self.active_tab) {
                    tab.title = title;
                    tab.path = Some(path.to_string_lossy().to_string());
                    tab.graph = file.graph;
                }
                self.status_message = format!("{}: {}", tr("Сохранено", "Saved"), path.display());
                self.save_workspace();
            }
            Err(err) => {
                self.status_message = format!("{}: {}", tr("Ошибка сохранения", "Save failed"), err)
            }
        }
    }

    fn save_map(&mut self, save_as: bool) {
        let existing = self.tabs.get(self.active_tab).and_then(|t| t.path.clone());
        if !save_as {
            if let Some(path) = existing {
                self.save_map_to(PathBuf::from(path));
                return;
            }
        }
        let default_name = format!(
            "{}.uway",
            self.tabs
                .get(self.active_tab)
                .map(|t| t.title.as_str())
                .unwrap_or(tr("Карта", "Map"))
        );
        let mut dialog = rfd::FileDialog::new()
            .add_filter(tr("Карта UWay", "UWay map"), &["uway", "json"])
            .set_file_name(&default_name);
        if let Some(profile) = std::env::var_os("USERPROFILE") {
            let desktop = PathBuf::from(profile).join("Desktop");
            if desktop.exists() {
                dialog = dialog.set_directory(desktop);
            }
        }
        if let Some(path) = dialog.save_file() {
            self.save_map_to(path);
        }
    }

    fn open_map(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .add_filter(tr("Карта UWay", "UWay map"), &["uway", "json"])
            .pick_file()
        else {
            return;
        };
        let loaded = fs::read(&path)
            .ok()
            .and_then(|bytes| serde_json::from_slice::<MapFile>(&bytes).ok());
        if let Some(file) = loaded {
            self.sync_active_tab();
            let title = if file.title.trim().is_empty() {
                path.file_stem()
                    .and_then(|s| s.to_str())
                    .unwrap_or(tr("Карта", "Map"))
                    .to_string()
            } else {
                file.title
            };
            self.tabs.push(MapTab {
                title,
                path: Some(path.to_string_lossy().to_string()),
                graph: file.graph.clone(),
            });
            self.active_tab = self.tabs.len() - 1;
            self.tools.stack.clear();
            self.graph = file.graph;
            if self.graph.uid.is_empty() {
                self.graph.uid = features::uid();
            }
            self.reset_map_view();
            self.status_message = format!("{}: {}", tr("Открыта карта", "Opened"), path.display());
            self.save_workspace();
        } else {
            self.status_message =
                tr("Не удалось открыть карту UWay", "Could not open UWay map").into();
        }
    }
    fn snap_value(value: f32, step: f32) -> f32 {
        (value / step).round() * step
    }
    fn add_node_at(&mut self, world: Point) {
        let x = Self::snap_value(world.x, self.grid_step);
        let y = Self::snap_value(world.y, self.grid_step);
        let id = self.graph.add_node(x, y);
        if let Some(node) = self.graph.node_mut(id) {
            if EN.get() {
                node.title = "New card".into();
            }
            node.bounds.width = self.last_node_size.x.max(self.grid_step * 4.0);
            node.bounds.height = self.last_node_size.y.max(self.grid_step * 2.0);
            node.compact_width = node.bounds.width;
            node.compact_height = node.bounds.height;
        }
        self.selected = Some(id);
        self.routes_dirty = true;
    }
    fn add_node(&mut self) {
        let world = Point::new(
            (400.0 - self.pan.x) / self.zoom,
            (260.0 - self.pan.y) / self.zoom,
        );
        self.add_node_at(world);
    }
    fn connect_port(&mut self, id: u64, side: Side) {
        if let Some((from, from_side)) = self.connection_start {
            if from != id {
                self.graph
                    .connect(from, id, self.active_group_id, from_side, side);
                self.routes_dirty = true;
            }
            self.connection_start = None;
        } else {
            self.connection_start = Some((id, side));
        }
        self.selected = Some(id);
        self.selected_connection = None;
    }
    fn world_to_screen(&self, p: Point, origin: Pos2) -> Pos2 {
        Pos2::new(
            origin.x + p.x * self.zoom + self.pan.x,
            origin.y + p.y * self.zoom + self.pan.y,
        )
    }
    fn screen_to_world(&self, p: Pos2, origin: Pos2) -> Point {
        Point::new(
            (p.x - origin.x - self.pan.x) / self.zoom,
            (p.y - origin.y - self.pan.y) / self.zoom,
        )
    }
    fn refresh_routes(&mut self) {
        if self.routes_dirty {
            let mut options = RoutingOptions::default();
            options.grid_step = self.grid_step;
            let hidden = features::hidden(&self.graph);
            if hidden.is_empty() {
                self.routes = routing::route_graph(&self.graph, options);
            } else {
                let mut visible = self.graph.clone();
                visible.nodes.retain(|n| !hidden.contains(&n.id));
                visible
                    .connections
                    .retain(|c| !hidden.contains(&c.from) && !hidden.contains(&c.to));
                self.routes = routing::route_graph(&visible, options);
            }
            self.routes_dirty = false;
        }
    }
    fn begin_rename(&mut self, ctx: &egui::Context) {
        self.tools.rename = Some(self.tabs[self.active_tab].title.clone());
        ctx.memory_mut(|m| m.request_focus(egui::Id::new("map_name")));
    }

    fn rename_dialog(&mut self, ctx: &egui::Context) {
        let Some(name) = &mut self.tools.rename else {
            return;
        };
        let dialog = egui::Modal::new(egui::Id::new("rename_map")).show(ctx, |ui| {
            ui.set_width(310.);
            ui.heading(tr("Переименовать карту", "Rename map"));
            ui.add_space(8.);
            let enter = ui.input(|i| i.key_pressed(egui::Key::Enter));
            let input = ui.add(
                egui::TextEdit::singleline(name)
                    .id(egui::Id::new("map_name"))
                    .desired_width(f32::INFINITY),
            );
            let valid = !name.trim().is_empty();
            if ui.memory(|m| m.focused().is_none()) || (enter && !valid) {
                input.request_focus();
            }
            ui.add_space(8.);
            ui.horizontal(|ui| {
                let save = ui
                    .add_enabled(valid, egui::Button::new(tr("Переименовать", "Rename")))
                    .clicked();
                if ui.button(tr("Отмена", "Cancel")).clicked() {
                    ui.close();
                }
                save || (valid && enter)
            })
            .inner
        });
        if dialog.inner {
            self.tabs[self.active_tab].title = name.trim().to_owned();
            self.workspace_dirty = true;
            self.save_workspace();
        }
        if dialog.inner || dialog.should_close() {
            self.tools.rename = None;
        }
    }

    fn toolbar(&mut self, ctx: &egui::Context) {
        design::brand(ctx);
        egui::Area::new(egui::Id::new("toolbar"))
            .fixed_pos(ctx.content_rect().min + Vec2::new(18., 10.))
            .movable(false)
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing = Vec2::new(9., 5.);
                ui.horizontal(|ui| {
                    let mut switch_to = None;
                    let mut rename = false;
                    let mut close_index = None;
                    for (index, tab) in self.tabs.iter().enumerate() {
                        let active = index == self.active_tab;
                        let fill = if active {
                            Color32::from_rgb(38, 50, 66)
                        } else {
                            design::SURFACE
                        };
                        let stroke = BORDER;
                        egui::Frame::new()
                            .fill(fill)
                            .stroke(Stroke::new(1.0_f32, stroke))
                            .corner_radius(10.0)
                            .inner_margin(egui::Margin {
                                left: 13,
                                right: 7,
                                top: 4,
                                bottom: 4,
                            })
                            .show(ui, |ui| {
                                ui.horizontal(|ui| {
                                    let label = ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&tab.title).size(15.).color(
                                                if active {
                                                    Color32::WHITE
                                                } else {
                                                    Color32::from_rgb(185, 192, 202)
                                                },
                                            ),
                                        )
                                        .sense(Sense::click()),
                                    );
                                    if label.clicked() {
                                        switch_to = Some(index);
                                        rename = label.double_clicked();
                                    }
                                    if ui
                                        .add(
                                            egui::Button::new(
                                                egui::RichText::new("×")
                                                    .size(15.)
                                                    .color(Color32::from_rgb(161, 178, 197)),
                                            )
                                            .frame(false),
                                        )
                                        .on_hover_text(tr("Закрыть карту", "Close map"))
                                        .clicked()
                                    {
                                        close_index = Some(index);
                                    }
                                });
                            });
                    }
                    let plus =
                        ui.add(egui::Button::new(egui::RichText::new("+").size(23.)).frame(false));
                    if plus.on_hover_text(tr("Новая карта", "New map")).clicked() {
                        self.new_map_tab();
                    }
                    if let Some(index) = close_index {
                        self.close_tab(index);
                    } else if let Some(index) = switch_to {
                        self.switch_tab(index);
                        if rename {
                            self.begin_rename(ctx);
                        }
                    }
                });
                ui.add_space(3.0);
                ui.horizontal(|ui| {
                    let menu_frame = egui::Frame::new()
                        .fill(design::SURFACE)
                        .corner_radius(20.)
                        .inner_margin(egui::Margin::symmetric(10, 6));
                    menu_frame.show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.set_height(design::MENU_HEIGHT);
                            ui.spacing_mut().interact_size.y = design::MENU_HEIGHT;
                            ui.spacing_mut().item_spacing.x = 9.;
                            ui.visuals_mut().widgets.inactive.weak_bg_fill = Color32::TRANSPARENT;
                            ui.visuals_mut().widgets.inactive.bg_fill = Color32::TRANSPARENT;
                            design::menu(ui, tr("Файл", "File"), |ui| {
                                ui.set_min_width(245.0);
                                if ui.button(tr("Открыть…", "Open…")).clicked() {
                                    self.open_map();
                                    ui.close();
                                }
                                if ui
                                    .button(tr("Переименовать карту…", "Rename map…"))
                                    .clicked()
                                {
                                    self.begin_rename(ctx);
                                    ui.close();
                                }
                                ui.menu_button("Язык / Language", |ui| {
                                    for (en, label) in [(false, "Русский"), (true, "English")]
                                    {
                                        if ui.selectable_label(EN.get() == en, label).clicked() {
                                            EN.set(en);
                                            self.save_workspace();
                                            ui.close();
                                        }
                                    }
                                });
                                if ui
                                    .button(tr(
                                        "Сохранить                         Ctrl + S",
                                        "Save                         Ctrl + S",
                                    ))
                                    .clicked()
                                {
                                    self.save_map(false);
                                    ui.close();
                                }
                                if ui
                                    .button(tr(
                                        "Сохранить как…           Ctrl + Alt + S",
                                        "Save as…           Ctrl + Alt + S",
                                    ))
                                    .clicked()
                                {
                                    self.save_map(true);
                                    ui.close();
                                }
                                ui.separator();
                                if ui.button(tr("Закрыть карту", "Close map")).clicked()
                                {
                                    self.close_tab(self.active_tab);
                                    ui.close();
                                }
                                if ui.button(tr("Выход", "Exit")).clicked() {
                                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                                    ui.close();
                                }
                            });
                            design::menu(ui, tr("Правка", "Edit"), |ui| {
                                ui.set_min_width(225.0);
                                if ui
                                    .button(tr("Поиск    Ctrl + F", "Find    Ctrl + F"))
                                    .clicked()
                                {
                                    self.tools.search = true;
                                    self.tools.search_focus = true;
                                    ui.close();
                                }
                                ui.small(tr("Shift + протяжка — рамка", "Shift + drag to select"));
                                if ui
                                    .button(tr("Копировать    Ctrl + C", "Copy    Ctrl + C"))
                                    .clicked()
                                {
                                    self.copy_cards();
                                    ui.close();
                                }
                                if ui
                                    .button(tr("Вставить    Ctrl + V", "Paste    Ctrl + V"))
                                    .clicked()
                                {
                                    self.paste_cards();
                                    ui.close();
                                }
                                if ui
                                    .button(tr("Область выделения", "Selection area"))
                                    .clicked()
                                {
                                    self.tools.area = Some((String::new(), ACCENT));
                                    ui.close();
                                }
                                if ui.button(tr("Подпись линии", "Line label")).clicked()
                                {
                                    if let Some(edge) = self.selected_connection {
                                        self.edit_caption(edge);
                                    }
                                    ui.close();
                                }
                                ui.separator();
                                if ui
                                    .button(tr(
                                        "Отменить                         Ctrl + Z",
                                        "Undo                         Ctrl + Z",
                                    ))
                                    .clicked()
                                {
                                    self.undo();
                                    ui.close();
                                }
                                if ui
                                    .button(tr(
                                        "Повторить                        Ctrl + U",
                                        "Redo                        Ctrl + U",
                                    ))
                                    .clicked()
                                {
                                    self.redo();
                                    ui.close();
                                }
                            });
                            design::menu(ui, tr("Вид", "View"), |ui| {
                                ui.set_min_width(220.0);
                                ui.checkbox(&mut self.tools.mini, tr("Мини-карта", "Minimap"));
                                ui.checkbox(
                                    &mut self.tools.focus,
                                    tr("Фокус на связях", "Focus connections"),
                                );
                                if ui
                                    .button(tr("Презентация    F5", "Presentation    F5"))
                                    .clicked()
                                {
                                    self.start_show(ctx);
                                    ui.close();
                                }
                                ui.separator();
                                ui.checkbox(&mut self.show_grid, tr("Точки", "Dots"));
                                ui.separator();
                                ui.menu_button(
                                    tr("Авто-раскладка", "Auto layout"),
                                    |ui| {
                                        ui.set_min_width(150.0);
                                        for (label, direction) in [
                                            (
                                                tr("Сверху вниз", "Top to bottom"),
                                                LayoutDirection::TopToBottom,
                                            ),
                                            (
                                                tr("Слева направо", "Left to right"),
                                                LayoutDirection::LeftToRight,
                                            ),
                                        ] {
                                            if ui.button(label).clicked() {
                                                layout::apply_hierarchical(
                                                    &mut self.graph,
                                                    LayoutOptions {
                                                        direction,
                                                        ..Default::default()
                                                    },
                                                );
                                                self.graph.manual_routes.clear();
                                                self.routes_dirty = true;
                                                ui.close();
                                            }
                                        }
                                    },
                                );
                                if ui.button(tr("Сбросить масштаб", "Reset zoom")).clicked()
                                {
                                    self.zoom = 1.0;
                                    self.pan = Vec2::ZERO;
                                    ui.close();
                                }
                            });
                            ui.separator();
                            design::menu(
                                ui,
                                &format!("{}: {} px", tr("Шаг", "Step"), self.grid_step as u32),
                                |ui| {
                                    for step in [16.0_f32, 24.0, 32.0, 40.0] {
                                        if ui
                                            .selectable_value(
                                                &mut self.grid_step,
                                                step,
                                                format!("{} px", step as u32),
                                            )
                                            .clicked()
                                        {
                                            ui.close();
                                        }
                                    }
                                },
                            );
                            design::dots_label(ui);
                            let (track, toggle) =
                                ui.allocate_exact_size(Vec2::new(32., 18.), Sense::click());
                            if toggle
                                .on_hover_text(tr("Показать или скрыть точки", "Toggle grid dots"))
                                .clicked()
                            {
                                self.show_grid = !self.show_grid;
                            }
                            ui.painter().rect_filled(
                                track,
                                9.,
                                if self.show_grid { PRIMARY } else { BORDER },
                            );
                            let x = if self.show_grid {
                                track.right() - 9.
                            } else {
                                track.left() + 9.
                            };
                            ui.painter().circle_filled(
                                Pos2::new(x, track.center().y),
                                7.,
                                Color32::WHITE,
                            );
                            ui.separator();
                            let (reset, response) =
                                ui.allocate_exact_size(Vec2::splat(24.), Sense::click());
                            let center = reset.center();
                            let arc = (0..=24)
                                .map(|i| center + Vec2::angled(-1.6 + i as f32 * 0.22) * 7.)
                                .collect();
                            let ink = if response.hovered() {
                                ACCENT
                            } else {
                                Color32::WHITE
                            };
                            ui.painter()
                                .add(egui::Shape::line(arc, Stroke::new(1.7_f32, ink)));
                            ui.painter().add(egui::Shape::line(
                                vec![
                                    center + Vec2::new(2., -11.),
                                    center + Vec2::new(-2., -7.),
                                    center + Vec2::new(2., -3.),
                                ],
                                Stroke::new(1.7_f32, ink),
                            ));
                            if response
                                .on_hover_text(tr("Сбросить масштаб", "Reset zoom"))
                                .clicked()
                            {
                                self.zoom = 1.0;
                                self.pan = Vec2::ZERO;
                            }
                        });
                    });
                });
            });
        if self.show_palette {
            egui::Window::new(tr("Новая цветовая группа", "New color group"))
                .id(egui::Id::new("new_color_group_palette"))
                .collapsible(false)
                .resizable(false)
                .default_width(250.0)
                .show(ctx, |ui| {
                    ui.label(tr("Выбери любой цвет", "Choose a color"));
                    ui.horizontal(|ui| {
                        ui.color_edit_button_srgba(&mut self.new_group_color);
                        ui.label(format!(
                            "#{:02X}{:02X}{:02X}",
                            self.new_group_color.r(),
                            self.new_group_color.g(),
                            self.new_group_color.b()
                        ));
                    });
                    let already_used = self
                        .graph
                        .color_groups
                        .iter()
                        .any(|g| g.color == self.new_group_color);
                    if ui
                        .add_enabled(
                            !already_used,
                            egui::Button::new(tr("Добавить цветовую группу", "Add color group")),
                        )
                        .clicked()
                    {
                        if let Some(id) = self.graph.add_color_group(self.new_group_color) {
                            self.active_group_id = id;
                        }
                        self.show_palette = false;
                    }
                    if already_used {
                        ui.small(tr(
                            "Этот цвет уже используется",
                            "This color is already used",
                        ));
                    }
                    if ui.button(tr("Отмена", "Cancel")).clicked() {
                        self.show_palette = false;
                    }
                });
        }
    }

    fn undo(&mut self) {
        if let Some(previous) = self.undo_stack.pop() {
            self.redo_stack.push(self.graph.clone());
            self.graph = previous;
            self.routes_dirty = true;
            self.previous = self.graph.clone();
            self.workspace_dirty = true;
            self.sync_active_tab();
        }
    }
    fn redo(&mut self) {
        if let Some(next) = self.redo_stack.pop() {
            self.undo_stack.push(self.graph.clone());
            self.graph = next;
            self.routes_dirty = true;
            self.previous = self.graph.clone();
            self.workspace_dirty = true;
            self.sync_active_tab();
        }
    }
    fn open_editor(&mut self, id: u64) {
        if let Some(node) = self.graph.node(id) {
            self.tools.draft = node.details.clone();
            self.tools.preview = false;
            self.tools.link.clear();
            self.tools.error.clear();
            self.editor_title = node.title.clone();
            self.editor_description = node.description.clone();
            self.editor_node = Some(id);
        }
    }

    fn editor_window(&mut self, ctx: &egui::Context) {
        if self.tools.restore_window && (!self.tools.full || self.editor_node.is_none()) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
            self.tools.restore_window = false;
        }
        let Some(id) = self.editor_node else {
            self.tools.full = false;
            return;
        };
        let mut save = false;
        let mut cancel = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        let viewport = ctx.content_rect();
        let mut window = egui::Window::new(tr("Карточка", "Card"))
            .id(egui::Id::new(("uway_card_editor", self.tools.full)))
            .max_size(viewport.size() - Vec2::splat(40.))
            .title_bar(false)
            .resizable(true)
            .min_width(360.)
            .min_height(402.)
            .default_width(404.0)
            .default_height(510.)
            .default_pos(ctx.content_rect().right_top() + Vec2::new(-464., 90.))
            .frame(
                egui::Frame::window(&ctx.style())
                    .fill(Color32::from_rgb(31, 41, 54))
                    .corner_radius(20.)
                    .inner_margin(18),
            );
        if self.tools.full {
            window = window.fixed_rect(viewport.shrink(20.));
        }
        window.show(ctx, |ui| {
            ui.spacing_mut().item_spacing.y = 10.;
            ui.spacing_mut().interact_size.y = 28.;
            ui.horizontal(|ui| {
                ui.set_height(32.);
                let (badge, _) = ui.allocate_exact_size(Vec2::splat(24.0), Sense::hover());
                Icon::Book.paint(ui.painter(), badge.center(), 24., Color32::WHITE);
                ui.label(
                    egui::RichText::new(tr("Карточка", "Card"))
                        .size(15.)
                        .color(Color32::WHITE),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    cancel |= ui
                        .add(egui::Button::new(egui::RichText::new("×").size(21.)).frame(false))
                        .on_hover_text(tr("Закрыть", "Close"))
                        .clicked();
                    if ui
                        .button(if self.tools.full {
                            tr("Свернуть", "Restore")
                        } else {
                            tr("Развернуть", "Maximize")
                        })
                        .clicked()
                    {
                        self.tools.full = !self.tools.full;
                        if self.tools.full && ctx.input(|i| i.viewport().maximized == Some(false)) {
                            self.tools.restore_window = true;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
                        }
                    }
                });
            });

            ui.add(
                egui::TextEdit::singleline(&mut self.editor_title)
                    .font(design::heading(28.))
                    .hint_text(tr("Название карточки", "Card title"))
                    .frame(false)
                    .margin(0)
                    .desired_width(f32::INFINITY),
            );
            ui.horizontal(|ui| {
                ui.set_height(30.);
                ui.label(egui::RichText::new(tr("Описание", "Description")).size(15.));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.selectable_value(&mut self.tools.preview, true, tr("Просмотр", "Preview"))
                        .on_hover_text("Markdown");
                    ui.selectable_value(&mut self.tools.preview, false, tr("Текст", "Text"));
                });
            });
            // Reserve the footer and metadata before sizing the scrollable description.
            let extra = (ui.available_height() * 0.32).clamp(124., 240.);
            let height = (ui.available_height() - extra - 24. - 34. - 20.).max(42.);
            egui::Frame::new()
                .fill(Color32::from_rgb(35, 46, 61))
                .stroke(Stroke::new(1.0_f32, Color32::from_rgb(64, 82, 102)))
                .corner_radius(12.)
                .inner_margin(11)
                .show(ui, |ui| {
                    egui::ScrollArea::vertical()
                        .max_height(height)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            if self.tools.preview {
                                features::preview(ui, &self.editor_description);
                                return;
                            }
                            ui.add(
                                egui::TextEdit::multiline(&mut self.editor_description)
                                    .font(egui::FontId::proportional(16.))
                                    .hint_text(tr("Добавьте описание…", "Add description…"))
                                    .frame(false)
                                    .margin(0)
                                    .desired_width(f32::INFINITY)
                                    .desired_rows(1)
                                    .min_size(Vec2::new(0., height)),
                            );
                        });
                });

            egui::ScrollArea::vertical()
                .id_salt("details")
                .max_height(extra)
                .auto_shrink([false, false])
                .show(ui, |ui| self.details_ui(ui));
            ui.horizontal(|ui| {
                ui.set_height(34.);
                if let Some(node) = self.graph.node(id) {
                    status_badge(
                        ui.painter(),
                        ui.cursor().min + Vec2::new(0., 6.),
                        node.status,
                        1.,
                        13.,
                    );
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    save = ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(tr("Сохранить", "Save"))
                                    .size(14.)
                                    .color(Color32::WHITE),
                            )
                            .fill(PRIMARY)
                            .corner_radius(16.)
                            .min_size(Vec2::new(100., 34.)),
                        )
                        .clicked();
                    cancel |= ui
                        .add(
                            egui::Button::new(
                                egui::RichText::new(tr("Отмена", "Cancel")).size(14.),
                            )
                            .frame(false)
                            .min_size(Vec2::new(70., 34.)),
                        )
                        .clicked();
                });
            });
        });
        if save
            && !self.tools.draft.due.is_empty()
            && chrono::NaiveDate::parse_from_str(&self.tools.draft.due, "%Y-%m-%d").is_err()
        {
            self.tools.error = tr("Проверьте дату YYYY-MM-DD", "Check date YYYY-MM-DD").into();
            return;
        }
        if save {
            if let Some(node) = self.graph.node_mut(id) {
                node.title = self.editor_title.clone();
                node.description = self.editor_description.clone();
                node.details = self.tools.draft.clone();
            }
            self.editor_node = None;
        } else if cancel {
            self.editor_node = None;
        }
    }

    fn edit_caption(&mut self, edge: crate::model::Connection) {
        let key = edge.into();
        let text = self
            .graph
            .captions
            .iter()
            .find(|c| c.key == key)
            .map(|c| c.text.clone())
            .unwrap_or_default();
        self.tools.caption = Some((key, text));
    }
    fn card_context_menu(&mut self, ui: &mut egui::Ui, id: u64) {
        ui.set_width(256.);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
        if ui.button(tr("Редактировать", "Edit")).clicked() {
            self.open_editor(id);
            ui.close();
        }
        if ui.button(tr("Вложенная карта", "Nested map")).clicked() {
            self.tools.enter = Some(id);
            ui.close();
        }
        if let Some(n) = self.graph.node(id) {
            if let Some(key) = &n.details.jump {
                if ui.button(tr("Перейти к карте", "Go to map")).clicked() {
                    self.tools.jump = Some(key.clone());
                    ui.close();
                }
            }
            if ui.button(tr("Цветная область", "Color area")).clicked() {
                if !self.tools.multi.contains(&id) {
                    self.tools.multi.clear();
                    self.selected = Some(id);
                }
                self.tools.area = Some(n.details.area.clone().unwrap_or((String::new(), ACCENT)));
                ui.close();
            }
        }
        if self
            .graph
            .connections
            .iter()
            .any(|c| features::direction(c).0 == id)
            || self.graph.node(id).is_some_and(|n| n.details.folded)
        {
            if let Some(n) = self.graph.node_mut(id) {
                if ui
                    .button(if n.details.folded {
                        tr("Развернуть ветку", "Expand branch")
                    } else {
                        tr("Свернуть ветку", "Collapse branch")
                    })
                    .clicked()
                {
                    n.details.folded = !n.details.folded;
                    self.selected = Some(id);
                    self.selected_connection = None;
                    self.connection_start = None;
                    self.routes_dirty = true;
                    self.tools.multi.clear();
                    ui.close();
                }
            }
        }
        if ui
            .button(tr("Выбрать родителем", "Choose parent"))
            .clicked()
        {
            self.parent_pick_for = Some(id);
            self.connection_start = None;
            ui.close();
        }
        ui.menu_button(tr("Поменять статус", "Change status"), |ui| {
            for status in [
                NodeStatus::NotStarted,
                NodeStatus::InProgress,
                NodeStatus::Completed,
            ] {
                if ui.button(status_text(status)).clicked() {
                    if let Some(node) = self.graph.node_mut(id) {
                        node.status = status;
                    }
                    ui.close();
                }
            }
        });
        ui.separator();
        if ui.button(tr("Удалить", "Delete")).clicked() {
            self.graph.delete_node(id);
            self.tools.multi.remove(&id);
            if self.selected == Some(id) {
                self.selected = None;
            }
            if self
                .inline_edit
                .is_some_and(|(editing_id, _)| editing_id == id)
            {
                self.inline_edit = None;
            }
            self.routes_dirty = true;
            ui.close();
        }
    }

    fn group_choices(&mut self, ui: &mut egui::Ui) {
        for group in &self.graph.color_groups {
            let item = ui.selectable_label(
                self.active_group_id == group.id,
                format!(
                    "      {}",
                    if EN.get() {
                        group
                            .name
                            .replace("Бирюзовый", "Turquoise")
                            .replace("Группа ", "Group ")
                    } else {
                        group.name.clone()
                    }
                ),
            );
            ui.painter().circle_filled(
                item.rect.left_center() + Vec2::new(14., 0.),
                5.,
                group.color,
            );
            if item.clicked() {
                self.active_group_id = group.id;
                ui.close();
            }
        }
    }

    fn canvas(&mut self, ctx: &egui::Context) {
        if self.tools.mini && self.tools.play.is_none() {
            self.overview(ctx);
        }
        egui::CentralPanel::default()
            .frame(
                egui::Frame::new()
                    .fill(Color32::from_rgb(20, 24, 30))
                    .inner_margin(0),
            )
            .show(ctx, |ui| {
                if self.tools.play.is_some() {
                    ui.disable();
                }
                let (response, painter) =
                    ui.allocate_painter(ui.available_size(), Sense::click_and_drag());
                let viewport = response.rect;
                let origin = viewport.min + Vec2::new(0., design::ORIGIN_Y);
                if response.dragged_by(egui::PointerButton::Middle) {
                    self.pan += response.drag_delta();
                }
                if response.hovered() && self.dragging.is_none() {
                    let scroll = ui.input(|i| i.raw_scroll_delta.y);
                    if scroll != 0.0 {
                        if let Some(pointer) = ui.input(|i| i.pointer.hover_pos()) {
                            let before = self.screen_to_world(pointer, origin);
                            self.zoom = (self.zoom * (scroll * 0.002).exp()).clamp(0.25, 2.8);
                            let after = self.world_to_screen(before, origin);
                            self.pan += pointer - after;
                        }
                    }
                }
                painter.rect_filled(viewport, 0.0, Color32::from_rgb(20, 24, 30));
                if self.show_grid {
                    // Ненавязчивый точечный фон вместо клетчатой сетки.
                    let spacing = (self.grid_step * self.zoom).max(4.0);
                    let offset_x = self.pan.x.rem_euclid(spacing);
                    let offset_y = (self.pan.y + design::ORIGIN_Y).rem_euclid(spacing);
                    let dot_color = Color32::from_rgba_unmultiplied(125, 148, 180, 77);
                    let mut y = viewport.top() + offset_y;
                    while y < viewport.bottom() {
                        let mut x = viewport.left() + offset_x;
                        while x < viewport.right() {
                            painter.circle_filled(
                                Pos2::new(x, y),
                                (1.2 * self.zoom).clamp(0.65, 1.45),
                                dot_color,
                            );
                            x += spacing;
                        }
                        y += spacing;
                    }
                }
                self.refresh_routes();
                let zoom = self.zoom;
                let pan = self.pan;
                let to_screen = move |p: Point| {
                    Pos2::new(origin.x + p.x * zoom + pan.x, origin.y + p.y * zoom + pan.y)
                };
                let hidden = features::hidden(&self.graph);
                self.paint_areas(&painter, &to_screen, &hidden);
                let curves = rendering::draw_connections(
                    &painter,
                    &self.routes,
                    &to_screen,
                    self.zoom,
                    &self.graph,
                );
                for (i, r) in self.routes.iter().enumerate() {
                    if let Some(label) = self
                        .graph
                        .captions
                        .iter()
                        .find(|c| c.key == r.connection.into())
                    {
                        let Some(segment) = r
                            .points
                            .windows(2)
                            .max_by(|a, b| a[0].distance(a[1]).total_cmp(&b[0].distance(b[1])))
                        else {
                            continue;
                        };
                        let center =
                            curves[i]
                                .as_ref()
                                .map(|p| p[p.len() / 2])
                                .unwrap_or_else(|| {
                                    to_screen(segment[0]).lerp(to_screen(segment[1]), 0.5)
                                });
                        let text = painter.layout_no_wrap(
                            label.text.clone(),
                            egui::FontId::proportional(13.),
                            Color32::WHITE,
                        );
                        let pos = center - text.size() * zoom * 0.5;
                        painter.rect_filled(
                            Rect::from_min_size(pos, text.size() * zoom).expand(4.),
                            6.,
                            design::SURFACE,
                        );
                        design::scaled_text(&painter, pos, text, Color32::WHITE, zoom);
                    }
                }
                let line_hit = |pointer: Pos2, tolerance: f32| {
                    self.routes
                        .iter()
                        .enumerate()
                        .filter_map(|(index, route)| {
                            if let Some(curve) = &curves[index] {
                                let distance = curve
                                    .windows(2)
                                    .map(|p| distance_to_segment(pointer, p[0], p[1]))
                                    .min_by(f32::total_cmp)?;
                                Some((index, 1, distance))
                            } else {
                                route
                                    .points
                                    .windows(2)
                                    .enumerate()
                                    .map(|(i, p)| {
                                        (
                                            index,
                                            i,
                                            distance_to_segment(
                                                pointer,
                                                to_screen(p[0]),
                                                to_screen(p[1]),
                                            ),
                                        )
                                    })
                                    .min_by(|a, b| a.2.total_cmp(&b.2))
                            }
                        })
                        .filter(|hit| hit.2 <= tolerance)
                        .min_by(|a, b| a.2.total_cmp(&b.2))
                };
                let hovered_line = ui
                    .input(|i| i.pointer.interact_pos())
                    .and_then(|pos| line_hit(pos, 9.));

                // Захват сегмента линии: тянем его перпендикулярно самому сегменту.
                // После отпускания мыши вся получившаяся ортогональная полилиния
                // сохраняется как ручной маршрут.
                let pointer_now = ui.input(|i| i.pointer.interact_pos());
                let over_canvas = self.tools.play.is_none() && ui.rect_contains_pointer(viewport);
                let pressed = over_canvas
                    && ui.input(|i| i.pointer.button_pressed(egui::PointerButton::Primary));
                let primary_down =
                    ui.input(|i| i.pointer.button_down(egui::PointerButton::Primary));
                let released =
                    ui.input(|i| i.pointer.button_released(egui::PointerButton::Primary));
                if pressed && ui.input(|i| i.modifiers.shift) {
                    self.tools.marquee = pointer_now;
                    self.selected_connection = None;
                    self.selected = None;
                    self.tools.multi.clear();
                }
                if self.line_drag.is_none()
                    && pressed
                    && self.dragging.is_none()
                    && self.tools.marquee.is_none()
                {
                    if let Some(pointer_pos) = pointer_now {
                        let over_card = self
                            .graph
                            .nodes
                            .iter()
                            .filter(|n| !hidden.contains(&n.id))
                            .any(|node| {
                                let top_left = to_screen(Point::new(node.bounds.x, node.bounds.y));
                                let rect = Rect::from_min_size(
                                    top_left,
                                    Vec2::new(
                                        node.bounds.width * self.zoom,
                                        node.bounds.height * self.zoom,
                                    ),
                                );
                                rect.expand(12.0).contains(pointer_pos)
                            });
                        if let Some((ri, si, _)) = hovered_line.filter(|_| !over_card) {
                            let route = &self.routes[ri];
                            self.selected_connection = Some(route.connection);
                            self.selected = None;
                            self.line_drag = Some(LineDrag {
                                route_index: ri,
                                connection: route.connection,
                                segment_index: si,
                                original_points: route.points.clone(),
                                start_world: self.screen_to_world(pointer_pos, origin),
                            });
                        }
                    }
                }
                if let Some(drag) = self.line_drag.clone() {
                    if let Some(pointer_pos) = pointer_now {
                        let current = self.screen_to_world(pointer_pos, origin);
                        let original_a = drag.original_points[drag.segment_index];
                        let original_b = drag.original_points[drag.segment_index + 1];
                        let delta = if (original_a.y - original_b.y).abs() < 0.01 {
                            current.y - drag.start_world.y
                        } else {
                            current.x - drag.start_world.x
                        };
                        let snapped_delta = Self::snap_value(delta, self.grid_step);
                        if let Some(route) = self.routes.get_mut(drag.route_index) {
                            route.points = shifted_route(
                                &drag.original_points,
                                drag.segment_index,
                                snapped_delta,
                            );
                        }
                    }
                    if released || !primary_down {
                        if let Some(route) = self
                            .routes
                            .get(drag.route_index)
                            .filter(|r| r.points != drag.original_points)
                        {
                            self.graph.manual_routes.insert(
                                crate::model::ConnectionKey::from(drag.connection),
                                route.points.clone(),
                            );
                        }
                        self.line_drag = None;
                        self.routes_dirty = false;
                    }
                }

                if let Some(id) = self.dragging {
                    if primary_down {
                        if let Some(p) = pointer_now {
                            let w = self.screen_to_world(p, origin);
                            self.move_cards(id, w.x - self.drag_offset.x, w.y - self.drag_offset.y);
                        }
                    } else {
                        if let Some(n) = self.graph.node(id) {
                            self.move_cards(
                                id,
                                Self::snap_value(n.bounds.x, self.grid_step),
                                Self::snap_value(n.bounds.y, self.grid_step),
                            );
                        }
                        self.dragging = None;
                    }
                }
                let ids: Vec<_> = self
                    .graph
                    .nodes
                    .iter()
                    .filter(|n| !hidden.contains(&n.id))
                    .map(|n| n.id)
                    .collect();
                let mut clicked = None;
                let mut drag_start = None;
                let mut clicked_port = None;
                let pointer = ui.input(|i| i.pointer.interact_pos());
                let primary_clicked = over_canvas
                    && ui.input(|i| i.pointer.button_clicked(egui::PointerButton::Primary));
                // ЛКМ на свободной области перемещает всё рабочее поле.
                if self.tools.marquee.is_none()
                    && pressed
                    && viewport.contains(pointer.unwrap_or(Pos2::ZERO))
                {
                    let over_node = self
                        .graph
                        .nodes
                        .iter()
                        .filter(|n| !hidden.contains(&n.id))
                        .any(|n| {
                            let p = to_screen(Point::new(n.bounds.x, n.bounds.y));
                            Rect::from_min_size(
                                p,
                                Vec2::new(n.bounds.width * self.zoom, n.bounds.height * self.zoom),
                            )
                            .contains(pointer.unwrap_or(Pos2::ZERO))
                        });
                    if !over_node && self.line_drag.is_none() && self.resize_active.is_none() {
                        self.pan_drag_active = true;
                    }
                }
                if self.pan_drag_active && primary_down && !pressed {
                    self.pan += ui.input(|i| i.pointer.delta());
                }
                if released {
                    self.pan_drag_active = false;
                }
                let mut progress = std::collections::HashMap::<u64, (usize, usize)>::new();
                let mut unfinished = std::collections::HashSet::new();
                for n in &self.graph.nodes {
                    if let Some(parent) = n.parent_id {
                        let counts = progress.entry(parent).or_default();
                        counts.0 += usize::from(n.status == NodeStatus::Completed);
                        counts.1 += 1;
                    }
                    if n.status != NodeStatus::Completed {
                        unfinished.insert(n.id);
                    }
                }
                let blocked_ids: std::collections::HashSet<_> = self
                    .graph
                    .connections
                    .iter()
                    .filter_map(|c| {
                        let (from, to) = if c.reversed {
                            (c.to, c.from)
                        } else {
                            (c.from, c.to)
                        };
                        (unfinished.contains(&from) && unfinished.contains(&to)).then_some(to)
                    })
                    .collect();
                for id in ids {
                    let Some(node) = self.graph.node(id).cloned() else {
                        continue;
                    };
                    let bounds = node.bounds;
                    let min = to_screen(Point::new(bounds.x, bounds.y));
                    let rect = Rect::from_min_size(
                        min,
                        Vec2::new(bounds.width * self.zoom, bounds.height * self.zoom),
                    );
                    if !viewport.intersects(rect) {
                        continue;
                    }
                    // Видимые порты используют ту же grid-aware геометрию, что и маршрутизатор.
                    // Поэтому центр каждой синей точки совпадает с узлом точечной сетки
                    // и с фактической точкой подключения линии.
                    let port_points = [
                        (
                            Side::Top,
                            to_screen(
                                routing::grid_port_on(bounds, Side::Top, self.grid_step).point,
                            ),
                        ),
                        (
                            Side::Bottom,
                            to_screen(
                                routing::grid_port_on(bounds, Side::Bottom, self.grid_step).point,
                            ),
                        ),
                        (
                            Side::Left,
                            to_screen(
                                routing::grid_port_on(bounds, Side::Left, self.grid_step).point,
                            ),
                        ),
                        (
                            Side::Right,
                            to_screen(
                                routing::grid_port_on(bounds, Side::Right, self.grid_step).point,
                            ),
                        ),
                    ];
                    if pressed && self.tools.marquee.is_none() {
                        if let Some(p) = pointer {
                            if let Some((side, _)) =
                                port_points.iter().find(|(_, q)| q.distance(p) < 10.)
                            {
                                self.tools.wire = Some((id, *side, p));
                                self.pan_drag_active = false;
                            }
                        }
                    }
                    if primary_clicked {
                        if let Some(pos) = pointer {
                            if let Some((side, _)) = port_points
                                .iter()
                                .map(|(side, p)| (*side, p.distance(pos)))
                                .filter(|(_, d)| *d <= 10.0)
                                .min_by(|a, b| a.1.total_cmp(&b.1))
                            {
                                clicked_port = Some((id, side));
                            }
                        }
                    }
                    let interaction =
                        ui.interact(rect, egui::Id::new(("node", id)), Sense::click_and_drag());
                    interaction.context_menu(|ui| self.card_context_menu(ui, id));
                    if self.tools.marquee.is_none()
                        && self.tools.wire.is_none()
                        && clicked_port.is_none()
                        && self.resize_active.is_none()
                        && self.line_drag.is_none()
                        && interaction.drag_started_by(egui::PointerButton::Primary)
                    {
                        if let Some(pointer) = ui.input(|i| i.pointer.interact_pos()) {
                            let world = self.screen_to_world(pointer, origin);
                            drag_start = Some((
                                id,
                                Vec2::new(world.x - node.bounds.x, world.y - node.bounds.y),
                            ));
                        }
                    }
                    let selected = self.selected == Some(id) || self.tools.multi.contains(&id);
                    let is_parent_target = self
                        .parent_pick_for
                        .is_some_and(|child| child != id && !self.graph.is_descendant(id, child));
                    let z = self.zoom;
                    let hovered = self.tools.play.is_none() && ui.rect_contains_pointer(rect);
                    let fill = Color32::from_rgb(34, 44, 58);
                    let related = self.tools.focus
                        && self.selected.is_some_and(|f| {
                            self.graph
                                .connections
                                .iter()
                                .any(|c| (c.from == f && c.to == id) || (c.to == f && c.from == id))
                        });
                    let border = if selected {
                        ACCENT
                    } else if is_parent_target {
                        Color32::from_rgb(105, 185, 145)
                    } else if related {
                        Color32::from_rgb(92, 151, 218)
                    } else if hovered {
                        Color32::from_rgb(90, 113, 144)
                    } else {
                        BORDER
                    };
                    let radius = (26. * z)
                        .min(rect.height() / 3.)
                        .min(rect.width() / 2.)
                        .round();
                    painter.add(
                        egui::epaint::Shadow {
                            offset: [0, 3],
                            blur: 10,
                            spread: 0,
                            color: Color32::from_black_alpha(72),
                        }
                        .as_shape(rect, egui::CornerRadius::from(radius)),
                    );
                    painter.rect_filled(rect, radius, fill);
                    let upper = Rect::from_min_max(
                        rect.min,
                        rect.center_top() + Vec2::new(rect.width() * 0.5, radius + 1.),
                    );
                    painter.with_clip_rect(upper).rect_stroke(
                        rect.shrink(1.),
                        (radius - 1.).max(0.),
                        Stroke::new(1.0_f32, Color32::from_white_alpha(14)),
                        egui::StrokeKind::Inside,
                    );
                    painter.rect_stroke(
                        rect,
                        radius,
                        Stroke::new(if selected { 3.0_f32 } else { 1.0 }, border),
                        egui::StrokeKind::Inside,
                    );
                    let mut layout = design::CardLayout::new(bounds.width, bounds.height);
                    if node.description.trim().is_empty() && self.inline_edit != Some((id, false)) {
                        layout.fit_heading(&painter, bounds.height, &node.title);
                    }
                    let transform = egui::emath::TSTransform::new(rect.min.to_vec2(), z);
                    let header_h = layout.title.top().min(36.) * z;
                    let button_size = (25. * z).min(header_h);
                    let edit_rect = Rect::from_min_size(
                        Pos2::new(
                            rect.right() - button_size * 2.0 - 15.0 * self.zoom,
                            rect.top() + (header_h - button_size) * 0.5,
                        ),
                        Vec2::splat(button_size),
                    );
                    let expand_rect = Rect::from_min_size(
                        Pos2::new(
                            rect.right() - button_size - 10.0 * self.zoom,
                            rect.top() + (header_h - button_size) * 0.5,
                        ),
                        Vec2::splat(button_size),
                    );
                    let edit_response =
                        ui.interact(edit_rect, egui::Id::new(("edit_card", id)), Sense::click());
                    edit_response.context_menu(|ui| self.card_context_menu(ui, id));
                    let expand_response = ui.interact(
                        expand_rect,
                        egui::Id::new(("expand_card", id)),
                        Sense::click(),
                    );
                    expand_response.context_menu(|ui| self.card_context_menu(ui, id));
                    if self.resize_active.is_none()
                        && clicked_port.is_none()
                        && !edit_response.clicked()
                        && !expand_response.clicked()
                        && interaction.clicked()
                    {
                        clicked = Some(id);
                    }

                    if hovered {
                        Icon::Book.on_card(
                            &painter,
                            &edit_response,
                            tr("Заголовок и описание", "Title and description"),
                        );
                        Icon::Expand.on_card(
                            &painter,
                            &expand_response,
                            if node.expanded {
                                tr("Свернуть карточку", "Collapse card")
                            } else {
                                tr("Развернуть карточку", "Expand card")
                            },
                        );
                    }
                    if edit_response.clicked() {
                        self.open_editor(id);
                    }
                    if expand_response.clicked() {
                        if let Some(n) = self.graph.node_mut(id) {
                            let cx = n.bounds.x + n.bounds.width * 0.5;
                            let cy = n.bounds.y + n.bounds.height * 0.5;
                            if n.expanded {
                                n.bounds.width = n.compact_width.max(self.grid_step * 4.0);
                                n.bounds.height = n.compact_height.max(self.grid_step * 2.0);
                                n.expanded = false;
                            } else {
                                n.compact_width = n.bounds.width;
                                n.compact_height = n.bounds.height;
                                n.bounds.width += self.grid_step;
                                n.bounds.height += self.grid_step;
                                n.expanded = true;
                            }
                            n.bounds.x = cx - n.bounds.width * 0.5;
                            n.bounds.y = cy - n.bounds.height * 0.5;
                        }
                        self.routes_dirty = true;
                    }

                    // Размер макета задаётся в координатах карты. Масштаб влияет только на отрисовку.
                    let status_rect = status_badge(
                        &painter,
                        transform * layout.status,
                        node.status,
                        layout.status_scale * z,
                        11.,
                    );
                    for (title, area) in [(true, Some(layout.title)), (false, layout.description)] {
                        let editing = self.inline_edit == Some((id, title));
                        let Some(local) = area else {
                            if editing {
                                self.inline_edit = None;
                            }
                            continue;
                        };
                        let area = transform * local;
                        let field = egui::Id::new(("card_text", id, title));
                        let centered = title;
                        let mut font = if title {
                            design::heading(layout.title_size)
                        } else {
                            egui::FontId::proportional(14.)
                        };
                        if editing {
                            font.size *= z;
                            if let Some(n) = self.graph.node_mut(id) {
                                let input = if title {
                                    egui::TextEdit::singleline(&mut n.title).horizontal_align(
                                        if centered {
                                            egui::Align::Center
                                        } else {
                                            egui::Align::Min
                                        },
                                    )
                                } else {
                                    egui::TextEdit::multiline(&mut n.description).desired_rows(1)
                                };
                                ui.scope_builder(egui::UiBuilder::new().max_rect(area), |ui| {
                                    ui.shrink_clip_rect(area);
                                    let edit = ui.add_sized(
                                        area.size(),
                                        input.id(field).frame(false).margin(Vec2::ZERO).font(font),
                                    );
                                    if edit.lost_focus() {
                                        self.inline_edit = None;
                                    }
                                });
                            }
                        } else {
                            let text = if title {
                                &node.title
                            } else {
                                &node.description
                            };
                            let color = if title {
                                Color32::WHITE
                            } else {
                                Color32::from_rgb(198, 210, 226)
                            };
                            let lines = layout_ellipsis(
                                &painter,
                                text,
                                font,
                                color,
                                local.width(),
                                local.height(),
                            );
                            let y = if title {
                                (local.height() - lines.size().y) * 0.5
                            } else {
                                0.
                            };
                            let x = if centered {
                                (local.width() - lines.size().x) * 0.5
                            } else {
                                0.
                            };
                            design::scaled_text(
                                &painter.with_clip_rect(area),
                                transform * (local.min + Vec2::new(x, y)),
                                lines,
                                color,
                                z,
                            );
                            let hit = ui.interact(area, field.with("hit"), Sense::click());
                            hit.context_menu(|ui| self.card_context_menu(ui, id));
                            if hit.double_clicked() {
                                self.inline_edit = Some((id, title));
                                ctx.memory_mut(|m| m.request_focus(field));
                            }
                        }
                    }
                    let status_response = ui.interact(
                        status_rect,
                        egui::Id::new(("node_status", id)),
                        Sense::click(),
                    );
                    let status_clicked = status_response.clicked();
                    status_response
                        .on_hover_text(tr(
                            "Нажмите, чтобы переключить статус. ПКМ для выбора.",
                            "Click to cycle status. Right-click to choose.",
                        ))
                        .context_menu(|ui| {
                            ui.set_width(206.);
                            for status in [
                                NodeStatus::NotStarted,
                                NodeStatus::InProgress,
                                NodeStatus::Completed,
                            ] {
                                if ui.button(status_text(status)).clicked() {
                                    if let Some(n) = self.graph.node_mut(id) {
                                        n.status = status;
                                    }
                                    ui.close();
                                }
                            }
                        });
                    if status_clicked {
                        if let Some(n) = self.graph.node_mut(id) {
                            n.status = match n.status {
                                NodeStatus::NotStarted => NodeStatus::InProgress,
                                NodeStatus::InProgress => NodeStatus::Completed,
                                NodeStatus::Completed => NodeStatus::NotStarted,
                            };
                        }
                    }
                    // Захват границ и углов карточки. Дельта считается от начальной
                    // точки жеста, поэтому медленное движение мыши не теряется при snap-to-grid.

                    let pointer_pos = ui.input(|i| i.pointer.interact_pos());
                    let edge_flags = |pos: Pos2| {
                        // Порты соединений имеют приоритет над ресайзом: возле них
                        // курсор и нажатие должны оставаться доступными для прокладки линий.
                        let over_port = port_points
                            .iter()
                            .any(|(_, point)| point.distance(pos) <= (10.0 * self.zoom).max(8.0));
                        if over_port {
                            return (false, false, false, false);
                        }
                        if edit_rect.contains(pos)
                            || expand_rect.contains(pos)
                            || status_rect.contains(pos)
                        {
                            return (false, false, false, false);
                        }
                        design::resize_edges(rect, radius, pos)
                    };
                    if over_canvas && self.resize_active.is_none() {
                        if let Some(pos) = ui.input(|i| i.pointer.hover_pos()) {
                            let (near_l, near_r, near_t, near_b) = edge_flags(pos);
                            let horizontal_edge = near_l || near_r;
                            let vertical_edge = near_t || near_b;
                            let cursor = if horizontal_edge && vertical_edge {
                                if (near_l && near_t) || (near_r && near_b) {
                                    Some(egui::CursorIcon::ResizeNwSe)
                                } else {
                                    Some(egui::CursorIcon::ResizeNeSw)
                                }
                            } else if horizontal_edge {
                                Some(egui::CursorIcon::ResizeHorizontal)
                            } else if vertical_edge {
                                Some(egui::CursorIcon::ResizeVertical)
                            } else {
                                None
                            };
                            if let Some(cursor) = cursor {
                                ctx.set_cursor_icon(cursor);
                            }
                        }
                    }
                    if self.tools.marquee.is_none()
                        && self.tools.wire.is_none()
                        && self.resize_active.is_none()
                        && pressed
                    {
                        if let Some(pos) = pointer_pos {
                            let (near_l, near_r, near_t, near_b) = edge_flags(pos);
                            let mode = match (near_l, near_r, near_t, near_b) {
                                (true, _, true, _) => Some("left_top"),
                                (true, _, _, true) => Some("left_bottom"),
                                (_, true, true, _) => Some("right_top"),
                                (_, true, _, true) => Some("right_bottom"),
                                (true, _, _, _) => Some("left"),
                                (_, true, _, _) => Some("right"),
                                (_, _, true, _) => Some("top"),
                                (_, _, _, true) => Some("bottom"),
                                _ => None,
                            };
                            if let Some(mode) = mode {
                                self.resize_active = Some(ResizeDrag {
                                    id,
                                    mode: mode.to_string(),
                                    start: pos,
                                    original: bounds,
                                });
                                self.selected = Some(id);
                                self.dragging = None;
                                self.pan_drag_active = false;
                            }
                        }
                    }
                    if let Some(drag) = self.resize_active.clone().filter(|d| d.id == id) {
                        if ui.input(|i| i.pointer.primary_down()) {
                            if let Some(pos) = pointer_pos {
                                let delta = (pos - drag.start) / self.zoom;
                                let min_w = (self.grid_step * 4.0).max(112.);
                                let min_h = (self.grid_step * 2.0).max(80.);
                                let mut left = drag.original.x;
                                let mut top = drag.original.y;
                                let mut right = drag.original.x + drag.original.width;
                                let mut bottom = drag.original.y + drag.original.height;
                                if drag.mode.contains("left") {
                                    left = (left + delta.x).min(right - min_w);
                                }
                                if drag.mode.contains("right") {
                                    right = (right + delta.x).max(left + min_w);
                                }
                                if drag.mode.contains("top") {
                                    top = (top + delta.y).min(bottom - min_h);
                                }
                                if drag.mode.contains("bottom") {
                                    bottom = (bottom + delta.y).max(top + min_h);
                                }
                                if drag.mode.contains("left") {
                                    left =
                                        Self::snap_value(left, self.grid_step).min(right - min_w);
                                }
                                if drag.mode.contains("right") {
                                    right =
                                        Self::snap_value(right, self.grid_step).max(left + min_w);
                                }
                                if drag.mode.contains("top") {
                                    top = Self::snap_value(top, self.grid_step).min(bottom - min_h);
                                }
                                if drag.mode.contains("bottom") {
                                    bottom =
                                        Self::snap_value(bottom, self.grid_step).max(top + min_h);
                                }
                                if let Some(n) = self.graph.node_mut(id) {
                                    n.bounds = Bounds {
                                        x: left,
                                        y: top,
                                        width: right - left,
                                        height: bottom - top,
                                    };
                                    self.last_node_size =
                                        Vec2::new(n.bounds.width, n.bounds.height);
                                }
                                self.routes_dirty = true;
                            }
                        } else {
                            self.resize_active = None;
                        }
                    }
                    let d = &node.details;
                    let (done, count) = progress.get(&id).copied().unwrap_or_default();
                    if count > 0 {
                        let a = rect.left_bottom() + Vec2::new(24., -4.) * z;
                        let b = rect.right_bottom() - Vec2::new(24., 4.) * z;
                        painter.line_segment([a, b], Stroke::new(2. * z, BORDER));
                        if done > 0 {
                            painter.line_segment(
                                [a, a.lerp(b, done as f32 / count as f32)],
                                Stroke::new(2. * z, NodeStatus::Completed.color()),
                            );
                        }
                    }
                    let mut tags = vec![];
                    if d.folded {
                        tags.push(format!("+{}", features::branch(&self.graph, id).len()));
                    }
                    if count > 0 {
                        tags.push(format!("{}%", 100 * done / count));
                    }
                    if !d.tasks.is_empty() {
                        tags.push(format!(
                            "{}/{}",
                            d.tasks.iter().filter(|t| t.0).count(),
                            d.tasks.len()
                        ));
                    }
                    if d.priority > 0 {
                        tags.push("!".repeat(d.priority.min(3)));
                    }
                    let overdue = !d.due.is_empty()
                        && node.status != NodeStatus::Completed
                        && d.due.as_str()
                            < chrono::Local::now().format("%Y-%m-%d").to_string().as_str();
                    if !d.due.is_empty() {
                        tags.push(d.due.clone());
                    }
                    let blocked = blocked_ids.contains(&id);
                    if blocked {
                        tags.insert(0, tr("Зависит", "Waiting").into());
                    }
                    if !tags.is_empty() {
                        let color = if overdue {
                            Color32::LIGHT_RED
                        } else if blocked {
                            Color32::GOLD
                        } else {
                            ACCENT
                        };
                        let right = rect.right() - 10. * z;
                        let space = right - status_rect.right() - 4. * z;
                        if space > 10. * z {
                            let text = layout_ellipsis(
                                &painter,
                                &tags.join("  "),
                                egui::FontId::proportional(11.),
                                color,
                                space / z,
                                17.,
                            );
                            design::scaled_text(
                                &painter,
                                pos2(
                                    right - text.size().x * z,
                                    status_rect.center().y - text.size().y * z / 2.,
                                ),
                                text,
                                color,
                                z,
                            );
                        }
                        if hovered {
                            if blocked {
                                let names = self
                                    .graph
                                    .connections
                                    .iter()
                                    .filter_map(|c| {
                                        let (from, to) = if c.reversed {
                                            (c.to, c.from)
                                        } else {
                                            (c.from, c.to)
                                        };
                                        self.graph
                                            .node(from)
                                            .filter(|n| {
                                                to == id && n.status != NodeStatus::Completed
                                            })
                                            .map(|n| n.title.as_str())
                                    })
                                    .collect::<Vec<_>>()
                                    .join(", ");
                                tags.push(format!("{}: {names}", tr("Не завершены", "Unfinished")));
                            }
                            interaction.clone().on_hover_text(tags.join("  "));
                        }
                    }
                    for (side, point) in port_points {
                        if self.graph.connections.iter().any(|c| {
                            !hidden.contains(&c.from)
                                && !hidden.contains(&c.to)
                                && features::port_incoming(c, id, side)
                        }) {
                            continue;
                        }
                        let connection = self.graph.connections.iter().find(|c| {
                            !hidden.contains(&c.from)
                                && !hidden.contains(&c.to)
                                && ((c.from == id && c.from_side == side)
                                    || (c.to == id && c.to_side == side))
                        });
                        if connection.is_none() && !hovered && self.connection_start.is_none() {
                            continue;
                        }
                        let port_color =
                            connection.map_or(ACCENT, |c| self.graph.group_color(c.group_id));
                        let radius = (6.0 * self.zoom).clamp(3.2, 7.0);
                        painter.circle_filled(point, radius, port_color);
                        painter.circle_stroke(
                            point,
                            radius,
                            Stroke::new(0.8_f32, Color32::from_rgb(34, 54, 82)),
                        );
                    }
                }
                if let Some(start) = self.tools.marquee {
                    if let Some(end) = pointer {
                        let r = Rect::from_two_pos(start, end);
                        painter.rect_filled(r, 2., ACCENT.gamma_multiply(0.13));
                        painter.rect_stroke(
                            r,
                            2.,
                            Stroke::new(1.0_f32, ACCENT),
                            egui::StrokeKind::Inside,
                        );
                        self.tools.multi = self
                            .graph
                            .nodes
                            .iter()
                            .filter(|n| {
                                !hidden.contains(&n.id)
                                    && r.intersects(Rect::from_min_size(
                                        to_screen(Point::new(n.bounds.x, n.bounds.y)),
                                        n.bounds.rect().size() * zoom,
                                    ))
                            })
                            .map(|n| n.id)
                            .collect();
                    }
                    if !primary_down {
                        self.tools.marquee = None;
                    }
                }
                if let Some((from, side, start)) = self.tools.wire {
                    if let Some(end) = pointer.filter(|p| p.distance(start) > 10.) {
                        painter.line_segment(
                            [start, end],
                            Stroke::new(2.0_f32, self.graph.group_color(self.active_group_id)),
                        );
                        if released && over_canvas {
                            let w = self.screen_to_world(end, origin);
                            let target = self
                                .graph
                                .nodes
                                .iter()
                                .find(|n| {
                                    !hidden.contains(&n.id)
                                        && n.bounds.rect().expand(10. / zoom).contains(w.to_pos2())
                                })
                                .map(|n| n.id);
                            let to = target.unwrap_or_else(|| {
                                let size = self.last_node_size;
                                self.add_node_at(Point::new(
                                    w.x - size.x * 0.5,
                                    w.y - size.y * 0.5,
                                ));
                                let id = self.selected.unwrap();
                                self.graph.set_parent(id, from);
                                id
                            });
                            let dest =
                                if let Some(n) = self.graph.node(to).filter(|_| target.is_some()) {
                                    [Side::Top, Side::Bottom, Side::Left, Side::Right]
                                        .into_iter()
                                        .min_by(|a, b| {
                                            routing::grid_port_on(n.bounds, *a, self.grid_step)
                                                .point
                                                .distance(w)
                                                .total_cmp(
                                                    &routing::grid_port_on(
                                                        n.bounds,
                                                        *b,
                                                        self.grid_step,
                                                    )
                                                    .point
                                                    .distance(w),
                                                )
                                        })
                                        .unwrap()
                                } else {
                                    match side {
                                        Side::Top => Side::Bottom,
                                        Side::Bottom => Side::Top,
                                        Side::Left => Side::Right,
                                        Side::Right => Side::Left,
                                    }
                                };
                            if from != to {
                                self.graph
                                    .connect(from, to, self.active_group_id, side, dest);
                                self.routes_dirty = true;
                            }
                            self.connection_start = None;
                            clicked_port = None;
                        }
                    }
                    if !primary_down {
                        self.tools.wire = None;
                    }
                }
                if let Some((id, side)) = clicked_port {
                    self.connect_port(id, side);
                }
                if self.resize_active.is_none() {
                    if let Some((id, offset)) = drag_start {
                        if !self.tools.multi.contains(&id) {
                            self.tools.multi.clear();
                        }
                        self.selected_connection = None;
                        self.dragging = Some(id);
                        self.drag_offset = offset;
                        self.selected = Some(id);
                    }
                }
                if let Some(id) = clicked {
                    self.tools.multi.clear();
                    self.selected_connection = None;
                    if let Some(child) = self.parent_pick_for {
                        if self.graph.set_parent(child, id) {
                            self.routes_dirty = true;
                            self.selected = Some(child);
                        }
                        self.parent_pick_for = None;
                    } else {
                        self.selected = Some(id);
                        self.connection_start = None;
                        if let Some(n) = self.graph.node(id) {
                            self.last_node_size = Vec2::new(n.bounds.width, n.bounds.height);
                        }
                    }
                }
                response.context_menu(|ui| {
                    ui.set_width(248.);
                    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Extend);
                    if ui
                        .button(tr("+  Создать карточку", "+  Create card"))
                        .clicked()
                    {
                        if let Some(pos) = ui.input(|i| i.pointer.interact_pos()) {
                            self.context_create_at = Some(self.screen_to_world(pos, origin));
                        }
                        ui.close();
                    }
                    ui.menu_button(tr("Выбрать группу", "Select group"), |ui| {
                        self.group_choices(ui);
                    });
                });
                if let Some(world) = self.context_create_at.take() {
                    self.add_node_at(world);
                }
                if response.double_clicked() {
                    if let Some((i, _, _)) = hovered_line {
                        self.edit_caption(self.routes[i].connection);
                    }
                }
                if response.clicked() && clicked.is_none() {
                    self.tools.multi.clear();
                    let hit = hovered_line
                        .and_then(|(i, _, _)| self.routes.get(i))
                        .map(|r| r.connection);
                    self.selected_connection = hit;
                    if hit.is_some() {
                        self.selected = None;
                    } else {
                        self.selected = None;
                        self.connection_start = None;
                    }
                }
                if let Some((id, side)) = self.connection_start {
                    if let (Some(node), Some(pointer)) =
                        (self.graph.node(id), ui.input(|i| i.pointer.hover_pos()))
                    {
                        let p = routing::grid_port_on(node.bounds, side, self.grid_step).point;
                        let c = to_screen(p);
                        painter.line_segment(
                            [c, pointer],
                            Stroke::new(
                                1.5_f32,
                                Color32::from_rgba_unmultiplied(238, 153, 30, 180),
                            ),
                        );
                    }
                }
            });
        if self.tools.play.is_some() {
            return;
        }
        egui::Area::new(egui::Id::new("uway_bottom_right_controls"))
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-12.0, -10.0))
            .show(ctx, |ui| {
                egui::Frame::new().inner_margin(8).show(ui, |ui| {
                    ui.horizontal(|ui| {
                        ui.set_height(62.);
                        ui.spacing_mut().item_spacing.x = 10.;
                        if let Some(zoom) = design::zoom_panel(ui, self.zoom) {
                            let center =
                                ctx.content_rect().size() * 0.5 - Vec2::new(0., design::ORIGIN_Y);
                            self.pan = center - (center - self.pan) * (zoom / self.zoom);
                            self.zoom = zoom;
                        }
                        let color = self.graph.group_color(self.active_group_id);
                        let groups = Icon::Lines(color)
                            .button(ui, tr("Группы · Цвет линий", "Groups · Line color"));
                        egui::Popup::menu(&groups).show(|ui| {
                            ui.set_min_width(190.0);
                            self.group_choices(ui);
                            ui.separator();
                            if ui.button(tr("+  Новая группа", "+  New group")).clicked()
                            {
                                self.show_palette = true;
                                ui.close();
                            }
                        });
                        if Icon::Card
                            .button(ui, tr("Создать карточку", "Create card"))
                            .clicked()
                        {
                            self.add_node();
                        }
                    });
                });
            });
    }
}

impl eframe::App for UWayApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        // Горячие клавиши редактора.
        if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::S)) {
            let alt = ctx.input(|i| i.modifiers.alt);
            self.save_map(alt);
        }
        if !ctx.wants_keyboard_input() && self.editor_node.is_none() && self.tools.play.is_none() {
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::Z)) {
                self.undo();
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::U)) {
                self.redo();
            }
        }
        if !self.status_message.is_empty() {
            self.tools.toast = Some((std::mem::take(&mut self.status_message), Instant::now()));
        }
        self.before(ctx);
        if self.tools.play.is_none() {
            self.toolbar(ctx);
        }
        self.canvas(ctx);
        self.windows(ctx);
        self.editor_window(ctx);
        self.rename_dialog(ctx);
        if self.dragging.is_none() && self.resize_active.is_none() && self.graph != self.previous {
            self.workspace_dirty = true;
            self.undo_stack
                .push(std::mem::replace(&mut self.previous, self.graph.clone()));
            if self.undo_stack.len() > 100 {
                self.undo_stack.remove(0);
            }
            self.redo_stack.clear();
        }
        if self.tools.play.is_none()
            && self.editor_node.is_none()
            && !ctx.wants_keyboard_input()
            && ctx.input(|i| i.key_pressed(egui::Key::Delete))
        {
            if let Some(edge) = self.selected_connection.take() {
                let key = crate::model::ConnectionKey::from(edge);
                self.graph
                    .connections
                    .retain(|c| crate::model::ConnectionKey::from(*c) != key);
                self.graph.manual_routes.remove(&key);
                self.graph.captions.retain(|c| c.key != key);
                self.routes_dirty = true;
                self.status_message = tr("Линия удалена", "Line deleted").into();
            }
        }
        if self.workspace_dirty && self.last_workspace_save.elapsed() >= Duration::from_secs(2) {
            self.save_workspace();
        }
        ctx.request_repaint_after(Duration::from_secs(2));
    }
}

impl Drop for UWayApp {
    fn drop(&mut self) {
        self.save_workspace();
    }
}

#[cfg(test)]
mod tests;
