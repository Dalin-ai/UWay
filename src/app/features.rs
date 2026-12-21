use super::*;
use crate::model::{Caption, ConnectionKey, Details};
use base64::{Engine, engine::general_purpose::STANDARD};
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

#[derive(Default)]
pub(super) struct Tools {
    pub multi: HashSet<u64>,
    pub marquee: Option<Pos2>,
    pub clip: Option<Graph>,
    pub wire: Option<(u64, Side, Pos2)>,
    pub search: bool,
    pub query: String,
    pub mini: bool,
    pub overview: super::overview::Overview,
    pub focus: bool,
    pub rename: Option<String>,
    pub draft: Details,
    pub preview: bool,
    pub full: bool,
    pub restore_window: bool,
    pub link: String,
    pub error: String,
    pub search_focus: bool,
    pub target: Option<(Vec2, f32)>,
    pub play: Option<u64>,
    pub restore: Option<(Vec2, f32)>,
    pub area: Option<(String, Color32)>,
    pub caption: Option<(ConnectionKey, String)>,
    pub enter: Option<u64>,
    pub jump: Option<String>,
    pub stack: Vec<(Graph, u64, Vec2, f32)>,
    pub toast: Option<(String, Instant)>,
}
pub(super) fn uid() -> String {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos()
        .to_string()
}
pub(super) fn direction(c: &crate::model::Connection) -> (u64, u64) {
    if c.reversed {
        (c.to, c.from)
    } else {
        (c.from, c.to)
    }
}

// A shared destination stays visible when another visible branch reaches it.
pub(super) fn branch(graph: &Graph, root: u64) -> HashSet<u64> {
    let mut edges: HashMap<u64, Vec<u64>> = HashMap::new();
    for (a, b) in graph.connections.iter().map(direction) {
        edges.entry(a).or_default().push(b);
    }
    let mut descendants = HashSet::new();
    let mut pending = vec![root];
    while let Some(id) = pending.pop() {
        for &child in edges.get(&id).into_iter().flatten() {
            if child != root && descendants.insert(child) {
                pending.push(child);
            }
        }
    }
    let mut external: Vec<_> = graph
        .connections
        .iter()
        .map(direction)
        .filter(|(a, b)| *a != root && !descendants.contains(a) && descendants.contains(b))
        .map(|(_, b)| b)
        .collect();
    while let Some(id) = external.pop() {
        if descendants.remove(&id) {
            external.extend(edges.get(&id).into_iter().flatten().copied());
        }
    }
    descendants
}
pub(super) fn hidden(graph: &Graph) -> HashSet<u64> {
    graph
        .nodes
        .iter()
        .filter(|n| n.details.folded)
        .flat_map(|n| branch(graph, n.id))
        .collect()
}
pub(super) fn port_incoming(c: &crate::model::Connection, id: u64, side: Side) -> bool {
    if c.reversed {
        c.from == id && c.from_side == side
    } else {
        c.to == id && c.to_side == side
    }
}
fn markdown(ui: &mut egui::Ui, text: &str) {
    let mut code = false;
    for line in text.lines() {
        if line.starts_with("```") {
            code = !code;
            continue;
        }
        if code {
            ui.monospace(line);
            continue;
        }
        if line.is_empty() {
            ui.add_space(7.);
            continue;
        }
        if let Some(h) = line.strip_prefix("# ") {
            ui.heading(h);
            continue;
        }
        if line.starts_with("##") {
            ui.strong(line.trim_start_matches('#').trim());
            continue;
        }
        if line == "---" {
            ui.separator();
            continue;
        }
        let mut job = egui::text::LayoutJob::default();
        let mut rest = line;
        if let Some(s) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            job.append(
                "•  ",
                0.,
                egui::TextFormat {
                    color: ACCENT,
                    ..Default::default()
                },
            );
            rest = s;
        }
        while !rest.is_empty() {
            let marker = ["**", "`", "*"]
                .into_iter()
                .find(|m| rest.starts_with(m) && rest[m.len()..].contains(m));
            let (chunk, next) = if let Some(m) = marker {
                let end = m.len() + rest[m.len()..].find(m).unwrap();
                (&rest[m.len()..end], &rest[end + m.len()..])
            } else {
                let end = rest
                    .char_indices()
                    .skip(1)
                    .find(|(_, c)| *c == '*' || *c == '`')
                    .map_or(rest.len(), |x| x.0);
                (&rest[..end], &rest[end..])
            };
            job.append(
                chunk,
                0.,
                egui::TextFormat {
                    font_id: match marker {
                        Some("**") => design::heading(16.),
                        Some("`") => egui::FontId::monospace(15.),
                        _ => egui::FontId::proportional(16.),
                    },
                    color: Color32::WHITE,
                    italics: marker == Some("*"),
                    ..Default::default()
                },
            );
            rest = next;
        }
        ui.label(job);
    }
}
impl UWayApp {
    pub(super) fn root_graph(&self) -> Graph {
        let mut g = self.graph.clone();
        for (parent, id, _, _) in self.tools.stack.iter().rev() {
            let mut p = parent.clone();
            if let Some(n) = p.node_mut(*id) {
                n.details.nested = Some(Arc::new(g));
            }
            g = p;
        }
        g
    }
    pub(super) fn descend(&mut self, id: u64) {
        let Some(n) = self.graph.node(id) else { return };
        let next = n.details.nested.as_deref().cloned().unwrap_or_default();
        let parent = std::mem::replace(&mut self.graph, next);
        self.tools.stack.push((parent, id, self.pan, self.zoom));
        self.reset_map_view();
    }
    pub(super) fn ascend(&mut self) {
        if let Some((mut graph, id, pan, z)) = self.tools.stack.pop() {
            if let Some(n) = graph.node_mut(id) {
                n.details.nested = Some(Arc::new(std::mem::take(&mut self.graph)));
            }
            self.graph = graph;
            self.reset_map_view();
            self.pan = pan;
            self.zoom = z;
            self.selected = Some(id);
        }
    }
    pub(super) fn visible(&self) -> Vec<u64> {
        let skip = hidden(&self.graph);
        self.graph
            .nodes
            .iter()
            .filter(|n| !skip.contains(&n.id))
            .map(|n| n.id)
            .collect()
    }
    pub(super) fn chosen(&self) -> HashSet<u64> {
        if self.tools.multi.is_empty() {
            self.selected.into_iter().collect()
        } else {
            self.tools.multi.clone()
        }
    }
    pub(super) fn copy_cards(&mut self) {
        let ids = self.chosen();
        if ids.is_empty() {
            return;
        }
        let mut g = self.graph.clone();
        g.nodes.retain(|n| ids.contains(&n.id));
        g.connections
            .retain(|c| ids.contains(&c.from) && ids.contains(&c.to));
        self.tools.clip = Some(g);
    }
    pub(super) fn paste_cards(&mut self) {
        let Some(g) = self.tools.clip.clone() else {
            return;
        };
        let mut ids = HashMap::new();
        for n in &g.nodes {
            ids.insert(n.id, self.graph.next_node_id);
            self.graph.next_node_id += 1;
        }
        self.tools.multi.clear();
        for mut n in g.nodes {
            n.id = ids[&n.id];
            n.parent_id = n.parent_id.and_then(|id| ids.get(&id).copied());
            n.bounds.x += self.grid_step;
            n.bounds.y += self.grid_step;
            self.tools.multi.insert(n.id);
            self.graph.nodes.push(n);
        }
        for mut c in g.connections {
            let key = ConnectionKey::from(c);
            c.from = ids[&c.from];
            c.to = ids[&c.to];
            if let Some(group) = g.color_groups.iter().find(|a| a.id == c.group_id) {
                c.group_id = self
                    .graph
                    .color_groups
                    .iter()
                    .find(|a| a.color == group.color)
                    .map(|a| a.id)
                    .or_else(|| self.graph.add_color_group(group.color))
                    .unwrap_or(0);
            }
            self.graph.connections.push(c);
            if let Some(label) = g.captions.iter().find(|l| l.key == key) {
                self.graph.captions.push(Caption {
                    key: c.into(),
                    text: label.text.clone(),
                });
            }
        }
        self.selected_connection = None;
        self.selected = None;
        self.routes_dirty = true;
        self.copy_cards();
    }
    pub(super) fn move_cards(&mut self, id: u64, x: f32, y: f32) {
        let Some(n) = self.graph.node(id) else { return };
        let dx = x - n.bounds.x;
        let dy = y - n.bounds.y;
        let group = self.tools.multi.contains(&id);
        let moving = |i| i == id || group && self.tools.multi.contains(&i);
        for n in self.graph.nodes.iter_mut().filter(|n| moving(n.id)) {
            n.bounds.x += dx;
            n.bounds.y += dy;
        }
        self.graph
            .manual_routes
            .retain(|k, _| !moving(k.from) && !moving(k.to));
        self.routes_dirty = true;
    }
    pub(super) fn frame_card(&mut self, ctx: &egui::Context, id: u64) {
        let Some(n) = self.graph.node(id) else { return };
        let screen = ctx.content_rect();
        let r = n.bounds.rect();
        let z = if self.tools.play.is_some() {
            (screen.width() * 0.72 / r.width())
                .min(screen.height() * 0.7 / r.height())
                .clamp(0.25, 2.8)
        } else {
            self.zoom.max(1.)
        };
        self.tools.target = Some((
            screen.center().to_vec2() - Vec2::new(0., design::ORIGIN_Y) - r.center().to_vec2() * z,
            z,
        ));
        self.selected = Some(id);
        ctx.request_repaint();
    }
    pub(super) fn start_show(&mut self, ctx: &egui::Context) {
        let ids = self.visible();
        if let Some(id) = self
            .selected
            .filter(|i| ids.contains(i))
            .or_else(|| ids.first().copied())
        {
            self.tools.restore = Some((self.pan, self.zoom));
            self.tools.play = Some(id);
            self.tools.search = false;
            self.editor_node = None;
            self.frame_card(ctx, id);
        }
    }
    pub(super) fn before(&mut self, ctx: &egui::Context) {
        if let Some(id) = self.tools.enter.take() {
            self.descend(id);
        }
        if let Some(key) = self.tools.jump.take() {
            if let Some(i) = self.tabs.iter().position(|t| t.graph.uid == key) {
                self.switch_tab(i)
            } else {
                self.tools.toast = Some((
                    tr(
                        "Сначала откройте связанную карту",
                        "Open the linked map first",
                    )
                    .into(),
                    Instant::now(),
                ));
            }
        }
        let esc = ctx.input(|i| i.key_pressed(egui::Key::Escape));
        if let Some(id) = self.tools.play {
            let ids = self.visible();
            let index = ids.iter().position(|&i| i == id).unwrap_or(0);
            let mut prev = ctx.input(|i| i.key_pressed(egui::Key::ArrowLeft));
            let mut next = ctx
                .input(|i| i.key_pressed(egui::Key::ArrowRight) || i.key_pressed(egui::Key::Space));
            let mut stop = esc || ids.is_empty();
            egui::Area::new("slides".into())
                .anchor(egui::Align2::CENTER_BOTTOM, [0., -16.])
                .show(ctx, |ui| {
                    egui::Frame::popup(ui.style()).show(ui, |ui| {
                        ui.horizontal(|ui| {
                            prev |= ui.button("<").clicked();
                            ui.label(format!("{} / {}", index + 1, ids.len()));
                            next |= ui.button(">").clicked();
                            stop |= ui.button("Esc").clicked();
                        });
                    });
                });
            if stop {
                self.tools.play = None;
                self.tools.target = self.tools.restore.take();
            } else if next || prev {
                let id = ids[if next {
                    (index + 1) % ids.len()
                } else {
                    (index + ids.len() - 1) % ids.len()
                }];
                self.tools.play = Some(id);
                self.frame_card(ctx, id);
            }
        } else if self.editor_node.is_none() {
            if esc {
                self.tools.search = false;
                self.tools.multi.clear();
                self.connection_start = None;
                self.tools.caption = None;
                self.tools.area = None;
            }
            if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::F)) {
                self.tools.search = true;
                self.tools.search_focus = true;
            }
            if !ctx.wants_keyboard_input() {
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::C)) {
                    self.copy_cards();
                }
                if ctx.input_mut(|i| i.consume_key(egui::Modifiers::CTRL, egui::Key::V)) {
                    self.paste_cards();
                }
                if ctx.input(|i| i.key_pressed(egui::Key::F5)) {
                    self.start_show(ctx);
                }
                if ctx.input(|i| i.key_pressed(egui::Key::Delete))
                    && self.selected_connection.is_none()
                {
                    for id in self.chosen() {
                        self.graph.delete_node(id);
                    }
                    self.selected = None;
                    self.tools.multi.clear();
                    self.routes_dirty = true;
                }
            }
        }
        if let Some((p, z)) = self.tools.target {
            let t = 1. - (-12. * ctx.input(|i| i.stable_dt)).exp();
            self.pan += (p - self.pan) * t;
            self.zoom += (z - self.zoom) * t;
            if (self.pan - p).length() < 0.2 && (z - self.zoom).abs() < 0.001 {
                self.pan = p;
                self.zoom = z;
                self.tools.target = None;
            }
            ctx.request_repaint();
        }
    }

    pub(super) fn windows(&mut self, ctx: &egui::Context) {
        if self.tools.play.is_some() {
            return;
        }
        if let Some((parent, id, _, _)) = self.tools.stack.last() {
            let title = parent
                .node(*id)
                .map(|n| n.title.clone())
                .unwrap_or_default();
            egui::Area::new("back".into())
                .fixed_pos(pos2(18., 96.))
                .show(ctx, |ui| {
                    if ui
                        .button(format!("<  {}   /   {}", tr("Назад", "Back"), title))
                        .clicked()
                    {
                        self.ascend();
                    }
                });
        }
        if self.tools.search {
            let mut open = true;
            egui::Window::new(tr("Поиск", "Find"))
                .open(&mut open)
                .collapsible(false)
                .default_pos(pos2(24., 135.))
                .show(ctx, |ui| {
                    let input = ui.text_edit_singleline(&mut self.tools.query);
                    if self.tools.search_focus {
                        input.request_focus();
                        self.tools.search_focus = false;
                    }
                    let q = self.tools.query.to_lowercase();
                    let mut hit = None;
                    egui::ScrollArea::vertical()
                        .max_height(280.)
                        .show(ui, |ui| {
                            for n in self.graph.nodes.iter().filter(|n| {
                                n.title.to_lowercase().contains(&q)
                                    || n.description.to_lowercase().contains(&q)
                            }) {
                                if ui.button(&n.title).clicked()
                                    || input.lost_focus()
                                        && ctx.input(|i| i.key_pressed(egui::Key::Enter))
                                {
                                    hit = Some(n.id);
                                    break;
                                }
                            }
                        });
                    if let Some(id) = hit {
                        for i in self
                            .graph
                            .nodes
                            .iter()
                            .filter(|n| n.details.folded && branch(&self.graph, n.id).contains(&id))
                            .map(|n| n.id)
                            .collect::<Vec<_>>()
                        {
                            self.graph.node_mut(i).unwrap().details.folded = false;
                        }
                        self.routes_dirty = true;
                        self.frame_card(ctx, id);
                        self.tools.search = false;
                    }
                });
            self.tools.search &= open;
        }
        if let Some((key, text)) = &mut self.tools.caption {
            let mut open = true;
            let mut saved = false;
            egui::Window::new(tr("Подпись линии", "Line label"))
                .open(&mut open)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.text_edit_singleline(text);
                    if ui.button(tr("Сохранить", "Save")).clicked() {
                        self.graph.captions.retain(|c| c.key != *key);
                        if !text.trim().is_empty() {
                            self.graph.captions.push(Caption {
                                key: *key,
                                text: text.clone(),
                            });
                        }
                        saved = true;
                    }
                });
            if saved || !open {
                self.tools.caption = None;
            }
        }
        if let Some((name, color)) = &mut self.tools.area {
            let mut open = true;
            let mut save = false;
            egui::Window::new(tr("Область", "Area"))
                .open(&mut open)
                .show(ctx, |ui| {
                    ui.text_edit_singleline(name);
                    ui.color_edit_button_srgba(color);
                    save = ui.button(tr("Применить", "Apply")).clicked();
                    if ui.button(tr("Убрать область", "Remove area")).clicked() {
                        name.clear();
                        save = true;
                    }
                });
            if save {
                let area = self.tools.area.take().filter(|a| !a.0.trim().is_empty());
                for id in self.chosen() {
                    if let Some(n) = self.graph.node_mut(id) {
                        n.details.area = area.clone();
                    }
                }
            }
            if !open {
                self.tools.area = None;
            }
        }

        if let Some((msg, time)) = &self.tools.toast {
            if time.elapsed().as_secs() < 4 {
                egui::Area::new("notice".into())
                    .anchor(egui::Align2::CENTER_BOTTOM, [0., -16.])
                    .show(ctx, |ui| {
                        egui::Frame::popup(ui.style()).show(ui, |ui| {
                            ui.label(msg);
                        });
                    });
            }
        }
    }
    pub(super) fn details_ui(&mut self, ui: &mut egui::Ui) {
        let d = &mut self.tools.draft;
        ui.horizontal(|ui| {
            ui.set_height(32.);
            ui.spacing_mut().interact_size.y = 30.;
            ui.label(tr("Срок", "Due"));
            ui.add(
                egui::TextEdit::singleline(&mut d.due)
                    .hint_text("YYYY-MM-DD")
                    .desired_width(106.)
                    .margin(egui::Margin::symmetric(8, 5)),
            );
            let priorities = [
                tr("Приоритет", "Priority"),
                tr("Низкий", "Low"),
                tr("Средний", "Medium"),
                tr("Высокий", "High"),
            ];
            egui::ComboBox::from_id_salt("priority")
                .width(126.)
                .selected_text(priorities[d.priority.min(3)])
                .show_ui(ui, |ui| {
                    for (i, label) in priorities.iter().enumerate() {
                        ui.selectable_value(&mut d.priority, i, *label);
                    }
                });
        });
        egui::CollapsingHeader::new(format!(
            "{}  {} / {}",
            tr("Чек-лист", "Checklist"),
            d.tasks.iter().filter(|t| t.0).count(),
            d.tasks.len()
        ))
        .id_salt("tasks")
        .show(ui, |ui| {
            d.tasks.retain_mut(|(done, text)| {
                !ui.horizontal(|ui| {
                    ui.checkbox(done, "");
                    ui.add(
                        egui::TextEdit::singleline(text).desired_width(ui.available_width() - 42.),
                    );
                    ui.small_button("×").clicked()
                })
                .inner
            });
            if ui.button(tr("+ Пункт", "+ Item")).clicked() {
                d.tasks.push(Default::default());
            }
        });
        egui::CollapsingHeader::new(format!(
            "{}  ({})",
            tr("Вложения и ссылки", "Files and links"),
            d.files.len() + d.links.len()
        ))
        .id_salt("attachments")
        .show(ui, |ui| {
            d.files.retain(|(name, data)| {
                !ui.horizontal_wrapped(|ui| {
                    if ui
                        .button(name)
                        .on_hover_text(tr("Сохранить копию", "Save a copy"))
                        .clicked()
                    {
                        let safe = std::path::Path::new(name)
                            .file_name()
                            .and_then(|n| n.to_str())
                            .unwrap_or("file");
                        if let Some(path) = rfd::FileDialog::new().set_file_name(safe).save_file() {
                            if STANDARD
                                .decode(data.as_bytes())
                                .map_err(|_| ())
                                .and_then(|b| fs::write(path, b).map_err(|_| ()))
                                .is_err()
                            {
                                self.tools.error =
                                    tr("Не удалось сохранить файл", "Could not save file").into();
                            }
                        }
                    }
                    ui.small_button("×").clicked()
                })
                .inner
            });
            if ui.button(tr("+ Файл", "+ File")).clicked() {
                if let Some(path) = rfd::FileDialog::new().pick_file() {
                    match fs::read(&path) {
                        Ok(bytes) => d.files.push((
                            path.file_name()
                                .unwrap_or_default()
                                .to_string_lossy()
                                .into(),
                            STANDARD.encode(bytes).into(),
                        )),
                        Err(e) => self.tools.error = e.to_string(),
                    }
                }
            }
            d.links.retain(|url| {
                !ui.horizontal_wrapped(|ui| {
                    if url.starts_with("https://") || url.starts_with("http://") {
                        ui.hyperlink(url);
                    }
                    ui.small_button("×").clicked()
                })
                .inner
            });
            ui.horizontal(|ui| {
                ui.add(
                    egui::TextEdit::singleline(&mut self.tools.link)
                        .hint_text("https://")
                        .desired_width(190.),
                );
                if ui.button("+").clicked()
                    && (self.tools.link.starts_with("https://")
                        || self.tools.link.starts_with("http://"))
                {
                    d.links.push(std::mem::take(&mut self.tools.link));
                }
            });
            egui::ComboBox::from_id_salt("jump")
                .selected_text(
                    d.jump
                        .as_ref()
                        .and_then(|key| self.tabs.iter().find(|t| &t.graph.uid == key))
                        .map_or(tr("Ссылка на карту", "Map link"), |t| {
                            t.title.as_str()
                        }),
                )
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut d.jump, None, tr("Нет", "None"));
                    for (i, t) in self.tabs.iter().enumerate() {
                        if i != self.active_tab {
                            ui.selectable_value(&mut d.jump, Some(t.graph.uid.clone()), &t.title);
                        }
                    }
                });
        });
        if !self.tools.error.is_empty() {
            ui.colored_label(Color32::LIGHT_RED, &self.tools.error);
        }
    }
    pub(super) fn paint_areas(
        &self,
        p: &egui::Painter,
        screen: &impl Fn(Point) -> Pos2,
        hidden: &HashSet<u64>,
    ) {
        let mut areas = HashMap::new();
        for n in &self.graph.nodes {
            if hidden.contains(&n.id) {
                continue;
            }
            if let Some((name, color)) = &n.details.area {
                let r = n.bounds.rect();
                let rect = Rect::from_min_max(
                    screen(Point::new(r.left(), r.top())),
                    screen(Point::new(r.right(), r.bottom())),
                );
                let entry = areas.entry((name, *color)).or_insert(rect);
                *entry = entry.union(rect);
            }
        }
        for ((name, color), rect) in areas {
            let mut r = rect.expand(16. * self.zoom);
            r.min.y -= 24. * self.zoom;
            p.rect_filled(r, 16., color.gamma_multiply(0.09));
            p.rect_stroke(
                r,
                16.,
                Stroke::new(1.0_f32, color),
                egui::StrokeKind::Inside,
            );
            p.text(
                r.min + Vec2::new(14., 6.),
                egui::Align2::LEFT_TOP,
                name,
                design::heading(14. * self.zoom),
                color,
            );
        }
    }
}
pub(super) fn preview(ui: &mut egui::Ui, text: &str) {
    markdown(ui, text)
}
pub(super) fn tr(ru: &'static str, en: &'static str) -> &'static str {
    if EN.get() { en } else { ru }
}
thread_local! {pub(super) static EN:std::cell::Cell<bool>=const{std::cell::Cell::new(true)};}
pub(super) fn status_text(status: NodeStatus) -> &'static str {
    if !EN.get() {
        return status.label();
    }
    match status {
        NodeStatus::NotStarted => "Planned",
        NodeStatus::InProgress => "In progress",
        NodeStatus::Completed => "Done",
    }
}
