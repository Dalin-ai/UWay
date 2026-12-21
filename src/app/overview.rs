use super::*;
use egui::emath::TSTransform;

#[derive(Default)]
pub(super) struct Overview {
    center: Option<Pos2>,
    size: Option<Vec2>,
    moved: bool,
    scale: f32,
    grab: Option<Vec2>,
}

impl Overview {
    pub(super) fn reset_view(&mut self) {
        self.center = None;
        self.grab = None;
        self.moved = false;
    }

    fn follow(&mut self, rect: Rect, cursor: Pos2, dt: f32) {
        let axis = |p: f32, lo: f32, hi: f32| {
            let pressure = ((p - hi + 32.).max(0.) - (lo + 32. - p).max(0.)) / 32.;
            pressure.clamp(-1., 1.) * pressure.abs().min(1.)
        };
        let direction = Vec2::new(
            axis(cursor.x, rect.left(), rect.right()),
            axis(cursor.y, rect.top(), rect.bottom()),
        );
        if let Some(center) = self.center.as_mut() {
            *center += direction * (300. * dt.min(0.04) / self.scale);
        }
    }

    fn fit(&mut self, bounds: Rect, size: Vec2) {
        self.center = Some(bounds.center());
        self.scale = (size.x / bounds.width().max(1.))
            .min(size.y / bounds.height().max(1.))
            .clamp(0.00001, 0.22);
        self.grab = None;
    }

    fn transform(&self, rect: Rect) -> TSTransform {
        TSTransform::new(
            rect.center().to_vec2() - self.center.unwrap_or_default().to_vec2() * self.scale,
            self.scale,
        )
    }

    fn zoom_at(&mut self, rect: Rect, anchor: Pos2, factor: f32) {
        let world = self.transform(rect).inverse() * anchor;
        self.scale = (self.scale * factor).clamp(0.00001, 2.);
        self.center = Some(world - (anchor - rect.center()) / self.scale);
    }

    fn begin_drag(&mut self, view: Rect, at: Pos2) {
        self.moved = false;
        self.grab = Some(if view.contains(at) {
            at - view.center()
        } else {
            Vec2::ZERO
        });
    }
}

impl UWayApp {
    pub(super) fn overview(&mut self, ctx: &egui::Context) {
        let hidden = features::hidden(&self.graph);
        let nodes = self.graph.nodes.iter().filter(|n| !hidden.contains(&n.id));
        let bounds = nodes
            .clone()
            .map(|n| n.bounds.rect())
            .reduce(Rect::union)
            .unwrap_or(Rect::from_center_size(Pos2::ZERO, Vec2::new(1200., 700.)));
        let map = &mut self.tools.overview;
        egui::Area::new("overview".into())
            .movable(false)
            .anchor(egui::Align2::LEFT_BOTTOM, [18., -18.])
            .show(ctx, |ui| {
                egui::Frame::new()
                    .fill(design::SURFACE)
                    .corner_radius(16.)
                    .inner_margin(10)
                    .show(ui, |ui| {
                        let min_size = Vec2::new(216., 140.);
                        let max_size =
                            (ctx.content_rect().size() - Vec2::new(310., 150.)).max(min_size);
                        let size = map
                            .size
                            .unwrap_or(Vec2::new(316., 216.))
                            .clamp(min_size, max_size);
                        let (r, response) = ui.allocate_exact_size(size, Sense::click_and_drag());
                        let handle = Rect::from_min_size(
                            r.right_top() - Vec2::new(26., 0.),
                            Vec2::splat(26.),
                        );
                        let resize = ui
                            .interact(handle, ui.id().with("resize_overview"), Sense::drag())
                            .on_hover_cursor(egui::CursorIcon::ResizeNeSw)
                            .on_hover_text(tr("Размер мини-карты", "Resize minimap"));
                        if resize.dragged() {
                            let delta = resize.drag_delta();
                            map.size = Some(
                                (size + Vec2::new(delta.x, -delta.y)).clamp(min_size, max_size),
                            );
                            ctx.request_repaint();
                        }
                        let controls = Rect::from_min_size(
                            r.left_bottom() + Vec2::new(8., -36.),
                            Vec2::new(134., 28.),
                        );
                        let buttons = [("−", 30.), ("+", 30.), (tr("Вписать", "Fit"), 70.)];
                        let mut x = controls.left();
                        let widgets = buttons.map(|(label, width)| {
                            let rect =
                                Rect::from_min_size(pos2(x, controls.top()), Vec2::new(width, 28.));
                            x += width + 2.;
                            let resp = ui
                                .interact(rect, ui.id().with(label), Sense::click())
                                .on_hover_cursor(egui::CursorIcon::PointingHand);
                            (label, resp)
                        });
                        let fit = widgets[2].1.clicked();
                        let factor = if widgets[0].1.clicked() {
                            0.8
                        } else if widgets[1].1.clicked() {
                            1.25
                        } else {
                            1.
                        };
                        let viewport = ctx.content_rect();
                        let origin = viewport.min + Vec2::new(0., design::ORIGIN_Y);
                        let view_for = |pan: Vec2| {
                            Rect::from_min_size(
                                Pos2::ZERO - (pan + (origin - viewport.min)) / self.zoom,
                                viewport.size() / self.zoom,
                            )
                        };
                        if map.center.is_none() || fit {
                            map.fit(bounds.union(view_for(self.pan)), size - Vec2::new(24., 84.));
                        }
                        if factor != 1. {
                            map.zoom_at(r, r.center(), factor);
                        }
                        let mouse = ui.input(|i| i.pointer.interact_pos());
                        if response.hovered() && map.grab.is_none() {
                            let scroll = ui.input(|i| i.raw_scroll_delta.y);
                            if scroll != 0. {
                                map.zoom_at(r, mouse.unwrap_or(r.center()), (scroll * 0.002).exp());
                            }
                        }
                        if response.dragged_by(egui::PointerButton::Secondary) {
                            map.center = map.center.map(|c| c - response.drag_delta() / map.scale);
                        }
                        if map.grab.is_some() && ui.input(|i| i.pointer.primary_down()) {
                            if let Some(pos) = mouse {
                                map.moved |= ui.input(|i| i.pointer.delta() != Vec2::ZERO);
                                if map.moved {
                                    map.follow(r, pos, ui.input(|i| i.stable_dt));
                                }
                            }
                        }
                        let tx = map.transform(r);
                        if let Some(pos) = mouse {
                            let world = tx.inverse() * pos;
                            if response.contains_pointer()
                                && !controls.contains(pos)
                                && !handle.contains(pos)
                                && ui.input(|i| i.pointer.primary_pressed())
                            {
                                map.begin_drag(view_for(self.pan), world);
                            }
                            if let Some(grab) = map.grab {
                                self.tools.target = None;
                                self.pan = viewport.center()
                                    - origin
                                    - (world - grab).to_vec2() * self.zoom;
                                ctx.request_repaint();
                            }
                        }
                        if !ui.input(|i| i.pointer.primary_down()) {
                            map.grab = None;
                        }
                        let p = ui.painter_at(r);
                        p.rect_filled(r, 9., Color32::from_rgb(19, 24, 31));
                        for route in &self.routes {
                            p.add(egui::Shape::line(
                                route.points.iter().map(|q| tx * q.to_pos2()).collect(),
                                Stroke::new(
                                    1.0_f32,
                                    self.graph.group_color(route.connection.group_id),
                                ),
                            ));
                        }
                        for n in nodes {
                            let card = tx * n.bounds.rect();
                            p.rect_filled(
                                Rect::from_center_size(
                                    card.center(),
                                    card.size().max(Vec2::splat(2.)),
                                ),
                                3.,
                                n.status.color(),
                            );
                        }
                        let view = tx * view_for(self.pan);
                        p.rect_filled(view, 3., ACCENT.gamma_multiply(0.11));
                        p.rect_stroke(
                            view,
                            3.,
                            Stroke::new(1.6_f32, ACCENT),
                            egui::StrokeKind::Inside,
                        );
                        if response.hovered()
                            && mouse.is_some_and(|p| !controls.contains(p) && !handle.contains(p))
                        {
                            ctx.set_cursor_icon(if map.grab.is_some() {
                                egui::CursorIcon::Grabbing
                            } else {
                                egui::CursorIcon::Grab
                            });
                        }
                        for (label, button) in widgets {
                            p.rect_filled(
                                button.rect,
                                7.,
                                if button.hovered() {
                                    Color32::from_rgb(57, 78, 105)
                                } else {
                                    Color32::from_rgb(39, 51, 67)
                                },
                            );
                            p.text(
                                button.rect.center(),
                                egui::Align2::CENTER_CENTER,
                                label,
                                egui::FontId::proportional(14.),
                                Color32::WHITE,
                            );
                        }
                        let corner = r.right_top() + Vec2::new(-7., 7.);
                        for dist in [7., 13.] {
                            p.line_segment(
                                [corner - Vec2::new(dist, 0.), corner + Vec2::new(0., dist)],
                                Stroke::new(
                                    1.7_f32,
                                    if resize.hovered() {
                                        ACCENT
                                    } else {
                                        Color32::LIGHT_GRAY
                                    },
                                ),
                            );
                        }
                    });
            });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{Event, Modifiers, MouseWheelUnit, PointerButton};
    #[test]
    fn overview_keeps_drag_anchor_and_zooms_independently() {
        let ctx = egui::Context::default();
        let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
        app.tools.mini = true;
        app.zoom = 0.65;
        app.pan = Vec2::new(72., 35.);
        app.add_node_at(Point::new(100., 300.));
        let step = |app: &mut UWayApp, events| {
            ctx.run(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 820.))),
                    events,
                    ..Default::default()
                },
                |ctx| app.canvas(ctx),
            )
        };
        for _ in 0..15 {
            step(&mut app, vec![]);
        }
        let p = pos2(135., 707.);
        let click = |pos, pressed| Event::PointerButton {
            pos,
            pressed,
            button: PointerButton::Primary,
            modifiers: Modifiers::NONE,
        };
        step(&mut app, vec![Event::PointerMoved(p)]);
        let pan = app.pan;
        let scale = app.tools.overview.scale;
        step(&mut app, vec![click(p, true)]);
        assert!((app.pan - pan).length() < 0.001);
        let delta = Vec2::new(30., 16.);
        step(&mut app, vec![Event::PointerMoved(p + delta)]);
        let expected = pan - delta * app.zoom / scale;
        assert!((app.pan - expected).length() < 0.001);
        step(&mut app, vec![click(p + delta, false)]);
        for _ in 0..10 {
            step(&mut app, vec![]);
        }
        assert!((app.pan - expected).length() < 0.001);
        assert_eq!(scale, app.tools.overview.scale);
        step(
            &mut app,
            vec![Event::MouseWheel {
                unit: MouseWheelUnit::Point,
                delta: Vec2::new(0., 120.),
                modifiers: Modifiers::NONE,
            }],
        );
        assert!(app.tools.overview.scale > scale);
        assert_eq!(app.zoom, 0.65);
        assert!((app.pan - expected).length() < 0.001);

        // The viewport stays under the cursor while the overview pans at the edge.
        let edge = pos2(339., 707.);
        step(&mut app, vec![Event::PointerMoved(p), click(p, true)]);
        step(&mut app, vec![Event::PointerMoved(edge)]);
        let before = app.pan;
        for _ in 0..5 {
            step(&mut app, vec![]);
        }
        assert!(app.pan.x < before.x);
        step(&mut app, vec![click(edge, false)]);
        let after = app.pan;
        for _ in 0..5 {
            step(&mut app, vec![]);
        }
        assert_eq!(app.pan, after);
        let handle = pos2(334., 596.);
        let corner = handle + Vec2::new(72., -60.);
        step(&mut app, vec![Event::PointerMoved(handle)]);
        step(&mut app, vec![click(handle, true)]);
        step(&mut app, vec![Event::PointerMoved(corner)]);
        step(&mut app, vec![click(corner, false)]);
        let size = app
            .tools
            .overview
            .size
            .expect("dragging the top right grip resizes the map");
        assert!(size.x > 350. && size.y > 250.);
        assert_eq!(app.pan, after);
        let plus = pos2(81., 780.);
        let scale = app.tools.overview.scale;
        step(&mut app, vec![Event::PointerMoved(plus)]);
        step(&mut app, vec![click(plus, true)]);
        step(&mut app, vec![click(plus, false)]);
        assert!(app.tools.overview.scale > scale);
        assert_eq!(app.pan, after);
    }
}
