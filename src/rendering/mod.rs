use egui::{Color32, Painter, Pos2, Stroke};
use crate::{geometry::Point, model::ColorGroup, routing::RoutedConnection};

const EPS: f32 = 0.01;

#[derive(Clone, Copy)]
struct Segment { a: Point, b: Point, group: u64 }

fn horizontal(s: Segment) -> bool { (s.a.y - s.b.y).abs() < EPS }
fn same_line(a: Segment, b: Segment) -> bool {
    if a.group != b.group || horizontal(a) != horizontal(b) { return false; }
    if horizontal(a) { (a.a.y - b.a.y).abs() < EPS } else { (a.a.x - b.a.x).abs() < EPS }
}
fn interval(s: Segment) -> (f32, f32) {
    if horizontal(s) { (s.a.x.min(s.b.x), s.a.x.max(s.b.x)) }
    else { (s.a.y.min(s.b.y), s.a.y.max(s.b.y)) }
}

/// Объединяет совпадающие участки только внутри одной цветовой группы.
/// Геометрически пересекающиеся линии разных групп остаются независимыми.
fn merged_segments<'a>(routes: impl Iterator<Item=&'a RoutedConnection>) -> Vec<Segment> {
    let mut source = Vec::new();
    for route in routes {
        for pair in route.points.windows(2) {
            let (a,b) = (pair[0],pair[1]);
            if ((a.x-b.x).abs()<EPS || (a.y-b.y).abs()<EPS) && a.distance(b)>EPS {
                source.push(Segment { a,b,group:route.connection.group_id });
            }
        }
    }
    let mut output: Vec<Segment> = Vec::new();
    for segment in source.iter().copied() {
        let (slo,shi)=interval(segment);
        let mut cuts=vec![slo,shi];
        for other in source.iter().copied() {
            if same_line(segment,other) {
                let (lo,hi)=interval(other);
                if lo>slo+EPS && lo<shi-EPS {cuts.push(lo);}
                if hi>slo+EPS && hi<shi-EPS {cuts.push(hi);}
            }
        }
        cuts.sort_by(|a,b|a.total_cmp(b));
        cuts.dedup_by(|a,b|(*a-*b).abs()<EPS);
        for pair in cuts.windows(2) {
            let (lo,hi)=(pair[0],pair[1]); if hi-lo<EPS {continue;}
            let part=if horizontal(segment) { Segment{a:Point::new(lo,segment.a.y),b:Point::new(hi,segment.a.y),group:segment.group} }
                else { Segment{a:Point::new(segment.a.x,lo),b:Point::new(segment.a.x,hi),group:segment.group} };
            if !output.iter().any(|e|same_line(*e,part)&&(interval(*e).0-lo).abs()<EPS&&(interval(*e).1-hi).abs()<EPS) {output.push(part);}
        }
    }
    output
}

fn group_color(group:u64, groups:&[ColorGroup])->Color32 {
    groups.iter().find(|g| g.id == group).map(|g| g.color).unwrap_or(Color32::from_rgb(0,210,220))
}


#[derive(Clone, Copy)]
struct Crossing { point: Point, under: Segment, over: Segment }

fn perpendicular_crossings(segments: &[Segment]) -> Vec<Crossing> {
    let mut result = Vec::new();
    for i in 0..segments.len() {
        for j in (i+1)..segments.len() {
            let a=segments[i]; let b=segments[j];
            if a.group==b.group || horizontal(a)==horizontal(b) { continue; }
            let (h,v)=if horizontal(a) {(a,b)} else {(b,a)};
            let x=v.a.x; let y=h.a.y;
            let (h0,h1)=interval(h); let (v0,v1)=interval(v);
            // Пересечение должно лежать внутри обоих участков, не на их концах.
            if x>h0+EPS && x<h1-EPS && y>v0+EPS && y<v1-EPS {
                // Более высокий id группы стабильно проходит "мостом" поверх другой линии.
                let (under,over)=if h.group>v.group {(v,h)} else {(h,v)};
                if !result.iter().any(|c: &Crossing| (c.point.x-x).abs()<EPS && (c.point.y-y).abs()<EPS) {
                    result.push(Crossing{point:Point::new(x,y),under,over});
                }
            }
        }
    }
    result
}

fn draw_bridge(painter:&Painter,crossing:Crossing,to_screen:&impl Fn(Point)->Pos2,zoom:f32,width:f32,_bg:Color32,groups:&[ColorGroup]) {
    // Нижний участок заранее разрывается в draw_connections. Здесь рисуем
    // только верхнюю дугу, без закрашивания фона: прямоугольная/круглая
    // подложка давала заметный тёмный ореол на пересечении.
    let half=(7.0*zoom.clamp(0.65,1.4))/zoom.max(0.1);
    let over_horizontal=horizontal(crossing.over);
    let mut arc=Vec::with_capacity(9);
    for i in 0..9 {
        let t=i as f32/8.0;
        let along=(t-0.5)*2.0*half;
        let lift=(std::f32::consts::PI*t).sin()*(3.8*zoom).clamp(3.0,5.5)/zoom.max(0.1);
        let p=if over_horizontal { Point::new(crossing.point.x+along,crossing.point.y-lift) }
            else { Point::new(crossing.point.x+lift,crossing.point.y+along) };
        arc.push(to_screen(p));
    }
    painter.add(egui::Shape::line(arc,Stroke::new(width,group_color(crossing.over.group,groups))));
}

fn nine() -> usize { 9 }

// Скругляем только изолированные углы. Развилки и мостики остаются на сетке.
fn round_corners(
    painter: &Painter, segments: &mut [Segment], crossings: &[Crossing],
    screen: &impl Fn(Point) -> Pos2, groups: &[ColorGroup], width: f32, zoom: f32,
) {
    let original = segments.to_vec();
    for (i, &h) in original.iter().enumerate().filter(|(_, s)| horizontal(**s)) {
        for (j, &v) in original.iter().enumerate() {
            if h.group != v.group || horizontal(v) { continue; }
            let corner = Point::new(v.a.x, h.a.y);
            let left = corner.distance(h.a) < EPS;
            let top = corner.distance(v.a) < EPS;
            if !left && corner.distance(h.b) > EPS { continue; }
            if !top && corner.distance(v.b) > EPS { continue; }
            if original.iter().enumerate().any(|(k,s)| k != i && k != j &&
                (s.a.distance(corner) < EPS || s.b.distance(corner) < EPS)) { continue; }
            let radius = (20. / zoom).min(h.a.distance(h.b)*0.45).min(v.a.distance(v.b)*0.45);
            if crossings.iter().any(|c| c.point.distance(corner) < radius+10./zoom) { continue; }
            let a = Point::new(corner.x + if left { radius } else { -radius }, corner.y);
            let b = Point::new(corner.x, corner.y + if top { radius } else { -radius });
            if left { segments[i].a = a; } else { segments[i].b = a; }
            if top { segments[j].a = b; } else { segments[j].b = b; }
            let curve = egui::epaint::QuadraticBezierShape::from_points_stroke(
                [screen(a), screen(corner), screen(b)], false, Color32::TRANSPARENT,
                Stroke::new(width, group_color(h.group, groups)));
            painter.add(curve);
        }
    }
}

// Only smooth simple automatic doglegs in clear space. Manual paths, obstacles
// and crossings keep their original grid geometry and bridge rendering.
fn smooth_link(route:&RoutedConnection, graph:&crate::model::Graph, routes:&[RoutedConnection], screen:&impl Fn(Point)->Pos2) -> Option<Vec<Pos2>> {
    let edge = route.connection;
    let [a,b,c,d] = route.points.as_slice() else { return None };
    if graph.manual_routes.contains_key(&edge.into()) { return None; }
    let area = egui::Rect::from_two_pos(a.to_pos2(),d.to_pos2());
    if !area.contains(b.to_pos2()) || !area.contains(c.to_pos2()) || area.width().min(area.height()) < 4. { return None; }
    if graph.nodes.iter().any(|n| n.id != edge.from && n.id != edge.to && n.bounds.rect().intersects(area.expand(6.))) { return None; }
    if routes.iter().any(|other| other.connection != edge && other.points.windows(2).any(|p|
        egui::Rect::from_two_pos(p[0].to_pos2(),p[1].to_pos2()).intersects(area.shrink(1.)))) { return None; }
    let (start,end) = (screen(*a),screen(*d));
    let delta = end-start;
    let tangent = if (a.y-b.y).abs() < EPS { egui::vec2(delta.x*0.58,0.) } else { egui::vec2(0.,delta.y*0.58) };
    let curve = egui::epaint::CubicBezierShape::from_points_stroke(
        [start,start+tangent,end-tangent,end],false,Color32::TRANSPARENT,Stroke::NONE);
    Some(curve.flatten(Some(0.35)))
}

pub fn draw_connections(painter:&Painter,routes:&[RoutedConnection],to_screen:&impl Fn(Point)->Pos2,zoom:f32, graph:&crate::model::Graph) -> Vec<Option<Vec<Pos2>>> {
    let groups = &graph.color_groups;
    let width=3.0*zoom.clamp(0.65,1.4)+1.0;
    let curves:Vec<_> = routes.iter().map(|route|smooth_link(route,graph,routes,to_screen)).collect();
    for (route,curve) in routes.iter().zip(&curves) {
        if let Some(path)=curve {
            painter.add(egui::Shape::line(path.clone(),Stroke::new(width,group_color(route.connection.group_id,groups))));
        }
    }
    let mut segments=merged_segments(routes.iter().zip(&curves).filter_map(|(route,c)| c.is_none().then_some(route)));
    let crossings=perpendicular_crossings(&segments);
    round_corners(painter,&mut segments,&crossings,to_screen,groups,width,zoom);
    // Сначала рисуем прямые участки. Разрыв делаем только в верхней линии,
    // чтобы нижняя оставалась непрерывной под прозрачной дугой мостика.
    let gap_world=(7.0*zoom.clamp(0.65,1.4))/zoom.max(0.1);
    for segment in segments.iter().copied() {
        let is_horizontal=horizontal(segment);
        let (lo,hi)=interval(segment);
        let mut gaps:Vec<(f32,f32)>=crossings.iter().filter_map(|c| {
            // Разрываем только прямой участок верхней линии: нижняя линия
            // остаётся непрерывной и видна под прозрачной дугой мостика.
            let part = c.over;
            let belongs_to_crossing = part.group==segment.group && horizontal(part)==is_horizontal &&
                if is_horizontal {(part.a.y-segment.a.y).abs()<EPS} else {(part.a.x-segment.a.x).abs()<EPS};
            if !belongs_to_crossing { return None; }
            let at=if is_horizontal {c.point.x} else {c.point.y};
            if at>lo+EPS && at<hi-EPS {Some(((at-gap_world).max(lo),(at+gap_world).min(hi)))} else {None}
        }).collect();
        gaps.sort_by(|a,b|a.0.total_cmp(&b.0));
        let mut cursor=lo;
        for (g0,g1) in gaps {
            if g0>cursor+EPS {
                let a=if is_horizontal {Point::new(cursor,segment.a.y)} else {Point::new(segment.a.x,cursor)};
                let b=if is_horizontal {Point::new(g0,segment.a.y)} else {Point::new(segment.a.x,g0)};
                painter.line_segment([to_screen(a),to_screen(b)],Stroke::new(width,group_color(segment.group,groups)));
            }
            cursor=cursor.max(g1);
        }
        if hi>cursor+EPS {
            let a=if is_horizontal {Point::new(cursor,segment.a.y)} else {Point::new(segment.a.x,cursor)};
            let b=if is_horizontal {Point::new(hi,segment.a.y)} else {Point::new(segment.a.x,hi)};
            painter.line_segment([to_screen(a),to_screen(b)],Stroke::new(width,group_color(segment.group,groups)));
        }
    }
    // Верхние дуги поверх разрывов верхних прямых участков; фон не закрашивается.
    for crossing in crossings {
        draw_bridge(painter,crossing,to_screen,zoom,width,Color32::TRANSPARENT,groups);
    }
    // Стрелка рисуется на конце маршрута; при reversed=true направление меняется на начало.
    for route in routes {
        if route.points.len() < 2 { continue; }
        let (tip, prev) = if route.connection.reversed {
            (route.points[0], route.points[1])
        } else {
            (route.points[route.points.len()-1], route.points[route.points.len()-2])
        };
        let tip = to_screen(tip);
        let prev = to_screen(prev);
        let delta = tip - prev;
        if delta.length_sq() < 0.01 { continue; }
        let dir = delta.normalized();
        let side = egui::vec2(-dir.y, dir.x);
        let size = (8.0 * zoom.clamp(0.75, 1.4)).max(6.0)+1.0;
        let base = tip - dir * size;
        let points = vec![tip, base + side * (size * 0.55), base - side * (size * 0.55)];
        painter.add(egui::Shape::convex_polygon(points, group_color(route.connection.group_id, groups), Stroke::NONE));
    }
    curves
}
