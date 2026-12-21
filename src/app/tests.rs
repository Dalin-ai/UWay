use super::*;
use egui::{Event, Shape, pos2};

#[test]
fn graph_controls_and_layout_menu() {
    let ctx = egui::Context::default();
    let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
    EN.set(false);
    let frame = |app: &mut UWayApp, pos: Pos2, pressed: Option<bool>| {
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Default::default(),
            });
        }
        let input = egui::RawInput {
            screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 820.))),
            events,
            ..Default::default()
        };
        ctx.run(input, |ctx| {
            app.toolbar(ctx);
            app.canvas(ctx);
            app.editor_window(ctx);
        })
    };
    let interact = |app: &mut UWayApp, pos, click| {
        frame(app, pos, None);
        if click {
            frame(app, pos, Some(true));
            frame(app, pos, Some(false));
        }
        frame(app, pos, None);
        frame(app, pos, None)
    };
    let label = |out: &egui::FullOutput, name: &str| {
        out.shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text().trim() == name => {
                    Some(t.visual_bounding_rect().center())
                }
                _ => None,
            })
            .unwrap_or_else(|| panic!("Missing {name}"))
    };
    interact(&mut app, Pos2::ZERO, false);
    let group = app.graph.add_color_group(Color32::RED).unwrap();
    let out = interact(&mut app, pos2(1178., 778.), true);
    interact(&mut app, label(&out, "Группа 2"), true);
    assert_eq!(app.active_group_id, group);
    interact(&mut app, pos2(1236., 778.), true);
    assert_eq!(app.graph.nodes.len(), 1);
    let id = app.graph.nodes[0].id;
    let top = ctx.content_rect().top() + 92. + app.graph.nodes[0].bounds.y;
    let right = app.graph.nodes[0].bounds.x + app.graph.nodes[0].bounds.width;
    let book = pos2(right - 53., top + 21.);
    let out = interact(&mut app, book, true);
    assert_eq!(app.editor_node, Some(id));
    app.editor_title = "Проверка".into();
    interact(&mut app, label(&out, "Сохранить"), true);
    assert_eq!(app.graph.nodes[0].title, "Проверка");
    let out = interact(&mut app, pos2(right - 22., top + 21.), true);
    assert!(app.graph.nodes[0].expanded);
    let child = app.graph.add_node(650., 520.);
    app.graph.set_parent(child, id);
    let out = interact(&mut app, label(&out, "Вид"), true);
    let out = interact(&mut app, label(&out, "Авто-раскладка"), false);
    let out = interact(&mut app, label(&out, "Слева направо"), true);
    assert!(app.graph.nodes[1].bounds.x > app.graph.nodes[0].bounds.x);
    assert_eq!(app.graph.nodes[1].bounds.y, app.graph.nodes[0].bounds.y);
    let out = interact(&mut app, label(&out, "Вид"), true);
    let out = interact(&mut app, label(&out, "Авто-раскладка"), false);
    interact(&mut app, label(&out, "Сверху вниз"), true);
    assert!(app.graph.nodes[1].bounds.y > app.graph.nodes[0].bounds.y);
    assert_eq!(app.graph.nodes[1].bounds.x, app.graph.nodes[0].bounds.x);
    assert_eq!(app.pan, Vec2::ZERO);
}

#[test]
fn preview_grows_with_card_and_survives_shrinking() {
    let ctx = egui::Context::default();
    let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
    app.add_node_at(Point::new(32., 32.));
    let description = "Описание ".repeat(120);
    app.graph.nodes[0].description = description.clone();
    let mut preview = |height, width, zoom| {
        app.graph.nodes[0].bounds.height = height;
        app.graph.nodes[0].bounds.width = width;
        app.zoom = zoom;
        let output = ctx.run(Default::default(), |ctx| app.canvas(ctx));
        output
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text().starts_with("Описание") => {
                    Some(t.galley.text().chars().count())
                }
                _ => None,
            })
            .unwrap_or(0)
    };
    assert_eq!(preview(128., 288., 1.), 0);
    assert_eq!(preview(128., 288., 2.), 0);
    let first = preview(160., 288., 1.);
    let taller = preview(224., 288., 1.);
    let wider = preview(224., 400., 1.);
    assert!(first > 0 && taller > first && wider > taller);
    assert_eq!(preview(96., 288., 1.), 0);
    assert_eq!(app.graph.nodes[0].description, description);
}

#[test]
fn all_titles_center_and_badges_stay_in_the_bottom_left() {
    let ctx = egui::Context::default();
    let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
    EN.set(false);
    app.add_node_at(Point::new(32., 32.));
    app.graph.nodes[0].title = "Сайт".into();
    for (width, height) in [
        (192., 64.),
        (224., 128.),
        (256., 128.),
        (320., 96.),
        (320., 128.),
        (416., 224.),
    ] {
        for zoom in [0.75, 1., 1.5] {
            app.zoom = zoom;
            app.graph.nodes[0].bounds = Bounds::new(32., 32., width, height);
            let out = ctx.run(Default::default(), |ctx| app.canvas(ctx));
            let text_rect = |name: &str| {
                out.shapes
                    .iter()
                    .find_map(|s| match &s.shape {
                        Shape::Text(t) if t.galley.text() == name => {
                            Some(Rect::from_min_size(t.pos, t.galley.size()))
                        }
                        _ => None,
                    })
                    .unwrap()
            };
            let title = text_rect("Сайт");
            let status = text_rect(NodeStatus::NotStarted.label());
            let card = Rect::from_min_size(
                pos2(32. * zoom, design::ORIGIN_Y + 32. * zoom),
                Vec2::new(width, height) * zoom,
            );
            assert!((title.center().x - card.center().x).abs() < 1.);
            assert!(title.height() / zoom >= 20.);
            assert!(status.left() - card.left() < 30. * zoom);
            assert!(card.bottom() - status.center().y < 20. * zoom);
            assert!(title.bottom() <= status.top());
        }
    }
}

#[test]
fn menu_labels_align_to_panel_center() {
    let ctx = egui::Context::default();
    let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
    EN.set(false);
    let mut out = egui::FullOutput::default();
    for _ in 0..24 {
        out = ctx.run(Default::default(), |ctx| app.toolbar(ctx));
    }
    let panel = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Rect(r) if r.rect.width() > 400. && (r.rect.height() - 40.).abs() < 1. => {
                Some(r.rect)
            }
            _ => None,
        })
        .expect("toolbar background");
    let cap = ctx
        .fonts_mut(|f| {
            f.layout_no_wrap(
                "Н".into(),
                egui::FontId::proportional(design::MENU_FONT),
                Color32::WHITE,
            )
        })
        .mesh_bounds
        .center()
        .y;
    for name in ["Файл", "Правка", "Вид", "Шаг: 32 px", "Точки"] {
        let bounds = out
            .shapes
            .iter()
            .find_map(|s| match &s.shape {
                Shape::Text(t) if t.galley.text() == name => Some(t.pos.y + cap),
                _ => None,
            })
            .expect(name);
        assert!(
            (bounds - panel.center().y).abs() <= 0.6,
            "{name}: {bounds:?} vs {panel:?}"
        );
    }
}
#[test]
fn card_text_stays_in_map_coordinates_during_zoom() {
    let ctx = egui::Context::default();
    let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
    app.show_grid = false;
    app.add_node_at(Point::new(0., 0.));
    app.graph.nodes[0].title = "Коротко".into();
    app.graph.nodes[0].description =
        "Описание с переносом строк на границе ширины карточки. ".repeat(6);
    for (width, height) in [(256., 128.), (256., 160.), (320., 192.), (224., 128.)] {
        app.graph.nodes[0].bounds = Bounds::new(0., 0., width, height);
        let mut reference = None;
        for percent in (25..=280).chain((25..=280).rev()) {
            let z = percent as f32 / 100.;
            app.zoom = z;
            app.pan = Vec2::new(615.3 - 120.8 * z, 379.7 - 72.3 * z);
            let origin = pos2(0., design::ORIGIN_Y) + app.pan;
            let out = ctx.run(Default::default(), |ctx| app.canvas(ctx));
            let mut rows = Vec::new();
            for s in &out.shapes {
                if let Shape::Text(t) = &s.shape {
                    if t.galley.text().contains('%') || t.galley.text().is_empty() {
                        continue;
                    }
                    for row in &t.galley.rows {
                        let p = (t.pos - origin + row.pos.to_vec2()) / z;
                        rows.push((row.text(), p, row.size.x / z));
                    }
                }
            }
            assert!(rows.iter().any(|(s, _, _)| s == "Коротко"));
            assert_eq!(
                rows.iter().any(|(s, _, _)| s.starts_with("Описание")),
                height > 128.
            );
            let baseline = reference.get_or_insert_with(|| rows.clone());
            assert_eq!(rows.len(), baseline.len());
            for ((line, pos, w), (expected, anchor, length)) in rows.iter().zip(baseline.iter()) {
                assert_eq!(line, expected);
                assert!(
                    (*pos - *anchor).length() < 0.002 && (w - length).abs() < 0.002,
                    "{percent}% {line} {pos:?} vs {anchor:?}"
                );
            }
        }
    }
}
#[test]
fn portable_nested_map_and_links() {
    use base64::{Engine, engine::general_purpose::STANDARD};
    let ctx = egui::Context::default();
    let dir = PathBuf::from("target").join(features::uid());
    fs::create_dir_all(&dir).unwrap();
    let mut app = UWayApp::with_workspace(&ctx, dir.join("session.json"));
    assert!(EN.get());
    assert_eq!(app.tabs[0].title, "Map 1");
    assert!(app.graph.nodes.is_empty());
    app.add_node_at(Point::new(0., 0.));
    let parent = app.selected.unwrap();
    let first = app.graph.uid.clone();
    app.new_map_tab();
    let second = app.graph.uid.clone();
    app.switch_tab(0);
    app.graph.node_mut(parent).unwrap().details.jump = Some(second.clone());
    app.descend(parent);
    app.add_node_at(Point::new(32., 32.));
    let d = &mut app.graph.nodes[0].details;
    d.tasks.push((true, "test".into()));
    d.files
        .push(("file.bin".into(), STANDARD.encode([0, 5, 255]).into()));
    d.due = "2027-01-02".into();
    app.begin_rename(&ctx);
    app.tools.rename = Some("  Проект  ".into());
    let _ = ctx.run(Default::default(), |ctx| app.rename_dialog(ctx));
    let input = egui::RawInput {
        events: vec![Event::Key {
            key: egui::Key::Enter,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: Default::default(),
        }],
        ..Default::default()
    };
    let _ = ctx.run(input, |ctx| app.rename_dialog(ctx));
    assert!(app.tools.rename.is_none());
    app.save_map_to(dir.join("portable.uway"));
    let saved: MapFile =
        serde_json::from_slice(&fs::read(dir.join("portable.uway")).unwrap()).unwrap();
    assert_eq!(saved.graph.uid, first);
    assert_eq!(saved.title, "Проект");
    let card = &saved.graph.nodes[0].details;
    let data = &card.nested.as_ref().unwrap().nodes[0].details;
    assert_eq!(
        STANDARD.decode(data.files[0].1.as_bytes()).unwrap(),
        [0, 5, 255]
    );
    assert!(data.tasks[0].0);
    app.ascend();
    assert_eq!(app.graph, saved.graph);
    app.tools.jump = card.jump.clone();
    let _ = ctx.run(Default::default(), |ctx| app.before(ctx));
    assert_eq!(app.graph.uid, second);
    EN.set(false);
    app.save_workspace();
    drop(app);
    let app = UWayApp::with_workspace(&ctx, dir.join("session.json"));
    assert!(!EN.get());
    assert_eq!(app.tabs[0].graph, saved.graph);
    assert_eq!(app.tabs[0].title, "Проект");
    drop(app);
    EN.set(false);
    fs::remove_file(dir.join("portable.uway")).unwrap();
    fs::remove_file(dir.join("session.json")).unwrap();
    fs::remove_dir(dir).unwrap();
}
#[test]
fn selection_branches_labels_and_arrows() {
    let ctx = egui::Context::default();
    let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
    let a = app.graph.add_node(0., 0.);
    let b = app.graph.add_node(512., 0.);
    app.graph.connect(a, b, 0, Side::Right, Side::Left);
    let mut edge = app.graph.connections[0];
    assert!(features::port_incoming(&edge, b, Side::Left));
    assert!(!features::port_incoming(&edge, a, Side::Right));
    edge.reversed = true;
    assert!(features::port_incoming(&edge, a, Side::Right));
    assert!(!features::port_incoming(&edge, b, Side::Left));
    app.graph.captions.push(crate::model::Caption {
        key: edge.into(),
        text: "build".into(),
    });
    app.tools.multi.extend([a, b]);
    app.copy_cards();
    app.paste_cards();
    app.move_cards(3, 64., 64.);
    assert_eq!(app.graph.nodes[3].bounds.x, 576.);
    assert_eq!(app.graph.captions[1].key.to, 4);
    app.graph.nodes[0].details.folded = true;
    assert_eq!(app.visible(), vec![1, 3, 4]);
    app.start_show(&ctx);
    assert_eq!(app.tools.play, Some(1));
}
#[test]
fn drag_to_create_and_english_toolbar() {
    let ctx = egui::Context::default();
    let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
    EN.set(true);
    app.add_node_at(Point::new(64., 160.));
    let start = routing::grid_port_on(app.graph.nodes[0].bounds, Side::Right, app.grid_step)
        .point
        .to_pos2()
        + Vec2::new(0., design::ORIGIN_Y);
    let end = start + Vec2::new(400., 0.);
    let mut step = |pos, pressed: Option<bool>| {
        let mut events = vec![Event::PointerMoved(pos)];
        if let Some(pressed) = pressed {
            events.push(Event::PointerButton {
                pos,
                pressed,
                button: egui::PointerButton::Primary,
                modifiers: Default::default(),
            });
        }
        ctx.run(
            egui::RawInput {
                events,
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1280., 820.))),
                ..Default::default()
            },
            |ctx| {
                app.toolbar(ctx);
                app.canvas(ctx);
            },
        )
    };
    step(start, None);
    step(start, None);
    step(start, Some(true));
    step(end, None);
    let out = step(end, Some(false));
    assert!(
        out.shapes
            .iter()
            .any(|s| matches!(&s.shape,Shape::Text(t) if t.galley.text()=="View"))
    );
    assert_eq!(app.graph.nodes.len(), 2);
    assert_eq!(app.graph.connections.len(), 1);
    assert_eq!(app.graph.nodes[1].title, "New card");
    EN.set(false);
}

#[test]
fn editor_expands_and_selection_box_moves_cards() {
    let ctx = egui::Context::default();
    let mut app = UWayApp::with_workspace(&ctx, PathBuf::new());
    EN.set(false);
    for x in [64., 416.] {
        app.add_node_at(Point::new(x, 128.));
    }
    let frame = |app: &mut UWayApp, events| {
        ctx.run(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(Pos2::ZERO, Vec2::new(1440., 880.))),
                events,
                modifiers: egui::Modifiers::SHIFT,
                ..Default::default()
            },
            |ctx| {
                app.canvas(ctx);
                app.editor_window(ctx);
            },
        )
    };
    let press = |pos, pressed| Event::PointerButton {
        pos,
        pressed,
        button: egui::PointerButton::Primary,
        modifiers: egui::Modifiers::SHIFT,
    };
    let a = pos2(32., 176.);
    let b = pos2(740., 425.);
    frame(&mut app, vec![]);
    frame(&mut app, vec![Event::PointerMoved(a), press(a, true)]);
    frame(&mut app, vec![Event::PointerMoved(b)]);
    frame(&mut app, vec![press(b, false)]);
    assert_eq!(app.tools.multi.len(), 2);
    app.open_editor(1);
    app.tools.full = true;
    for _ in 0..15 {
        frame(&mut app, vec![]);
    }
    let out = frame(&mut app, vec![]);
    let save = out
        .shapes
        .iter()
        .find_map(|s| match &s.shape {
            Shape::Text(t) if t.galley.text() == "Сохранить" => Some(t.pos),
            _ => None,
        })
        .unwrap();
    assert!(save.x > 1200. && save.y > 755., "{save:?}");
}

#[test]
fn old_map_loads_without_new_fields() {
    let mut graph = Graph::default();
    graph.add_node(32., 64.);
    let mut data = serde_json::to_value(graph).unwrap();
    for key in ["uid", "captions"] {
        data.as_object_mut().unwrap().remove(key);
    }
    data["nodes"][0].as_object_mut().unwrap().remove("details");
    let map: MapFile = serde_json::from_value(
        serde_json::json!({"format_version":1,"title":"Previous","graph":data}),
    )
    .unwrap();
    assert!(map.graph.nodes[0].details.tasks.is_empty());
    assert_eq!(map.graph.nodes[0].bounds.x, 32.);
}

#[test]
fn fold_follows_arrows_not_default_parent() {
    let mut g = Graph::default();
    for i in 0..7 {
        g.add_node(i as f32 * 400., 0.);
    }
    for (a, b) in [(1, 2), (2, 3), (4, 1), (3, 5), (6, 5), (5, 7)] {
        g.connect(a, b, 0, Side::Right, Side::Left);
    }
    g.nodes[0].details.folded = true;
    assert_eq!(features::hidden(&g), [2, 3].into_iter().collect());
    g.connections[1].reversed = true;
    assert_eq!(features::hidden(&g), std::collections::HashSet::new());
    g.connections[1].reversed = false;
    g.connect(3, 1, 0, Side::Top, Side::Bottom);
    assert_eq!(features::hidden(&g), [2, 3].into_iter().collect());
}
#[test]
fn scaled_labels_use_native_font_atlas() {
    let ctx = egui::Context::default();
    design::fonts(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        let p = ctx.debug_painter();
        for (label, font) in [
            ("Готово", egui::FontId::proportional(11.)),
            ("Новая карточка", design::heading(24.)),
        ] {
            let mut big = font.clone();
            big.size *= 2.5;
            let original = p.layout_no_wrap(label.into(), font, Color32::WHITE);
            let native = p.layout_no_wrap(label.into(), big, Color32::WHITE);
            let output = design::rasterized(&p, original, Color32::WHITE, 2.5);
            assert_eq!(
                output.rows[0].visuals.mesh.vertices,
                native.rows[0].visuals.mesh.vertices
            );
        }
    });
}

#[test]
fn rounded_card_resize_band() {
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::new(640., 224.));
    let hit = |x, y| design::resize_edges(rect, 26., pos2(x, y));
    for x in [-4., 0., 4.] {
        assert_eq!(hit(x, 80.), (true, false, false, false));
    }
    assert_eq!(hit(8., 8.), (true, false, true, false));
    assert_eq!(hit(0., 0.), (false, false, false, false));
    assert_eq!(hit(620., 100.), (false, false, false, false));
}

#[test]
fn large_empty_card_centers_and_fits_heading() {
    let ctx = egui::Context::default();
    design::fonts(&ctx);
    let _ = ctx.run(Default::default(), |ctx| {
        let painter = ctx.debug_painter();
        let mut layout = design::CardLayout::new(640., 224.);
        layout.fit_heading(&painter, 224., "пиво");
        assert_eq!(layout.title.center(), pos2(320., 112.));
        assert!(layout.title_size >= 55.);
        let mut long = design::CardLayout::new(640., 224.);
        long.fit_heading(&painter, 224., "Длинный заголовок большой карточки");
        assert!(long.title_size < layout.title_size);
    });
}
