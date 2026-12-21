use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};

use crate::geometry::{Point, Side};
use crate::model::{Connection, ConnectionKey, Graph};

#[derive(Clone, Debug)]
pub struct RoutedConnection {
    pub connection: Connection,
    /// Connected-component identity. Routes in one component may intentionally share corridors.
    pub component_id: u64,
    pub points: Vec<Point>,
}

#[derive(Clone, Copy, Debug)]
pub struct RoutingOptions {
    /// Свободное пространство между линией и посторонними карточками.
    pub clearance: f32,
    /// Длина шага, добавляемая к маршрутам в качестве альтернативных коридоров.
    pub lane_gap: f32,
    pub bend_penalty: f32,
    pub crossing_penalty: f32,
    /// Шаг мировой сетки, по которой выравниваются магистрали и точки входа.
    pub grid_step: f32,
}

impl Default for RoutingOptions {
    fn default() -> Self {
        Self {
            clearance: 18.0,
            lane_gap: 36.0,
            // Поворот значительно дороже дополнительной длины маршрута:
            // сначала минимизируем число поворотов, затем длину и конфликты.
            bend_penalty: 10_000.0,
            crossing_penalty: 180.0,
            grid_step: 32.0,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct PortKey(u64, u8);

#[derive(Clone, Copy)]
struct Obstacle {
    left: f32,
    right: f32,
    top: f32,
    bottom: f32,
}

#[derive(Clone, Copy)]
struct PortChoice {
    side_a: Side,
    side_b: Side,
    offset_a: f32,
    offset_b: f32,
}

/// Строит ортогональные маршруты. Каждая связь рассчитывается отдельно,
/// но уже проложенные линии учитываются как нежелательные пересечения.
/// Логический граф при этом не меняется.
pub fn route_graph(graph: &Graph, options: RoutingOptions) -> Vec<RoutedConnection> {
    let component_ids = connected_component_ids(graph);
    let mut routes = Vec::new();

    // yEd-inspired two-phase routing:
    // 1) select a shared backbone for each bus (color group + source port),
    // 2) attach every edge to that backbone and validate all branches.
    // Unlike the previous implementation, we do not route each edge first and
    // then try to coax later edges into following it.
    // Пользовательские маршруты имеют приоритет над автоматической прокладкой.
    // Они сохраняются как полилинии, пока пользователь сам не сбросит их
    // перемещением одной из связанных карточек.
    for edge in graph.connections.iter().copied() {
        if let Some(points) = graph.manual_routes.get(&ConnectionKey::from(edge)) {
            if points.len() >= 2 {
                let component_id = component_ids.get(&edge.from).copied().unwrap_or(edge.from);
                routes.push(RoutedConnection { connection: edge, component_id, points: points.clone() });
            }
        }
    }

    let mut bundles: HashMap<(u64, Side, u64), Vec<Connection>> = HashMap::new();
    for edge in graph.connections.iter().copied() {
        if graph.manual_routes.contains_key(&ConnectionKey::from(edge)) { continue; }
        bundles.entry((edge.from, edge.from_side, edge.group_id)).or_default().push(edge);
    }

    let mut keys: Vec<_> = bundles.keys().copied().collect();
    keys.sort_by_key(|(node, side, group)| (*group, *node, side_id(*side)));

    for key in keys {
        let mut edges = bundles.remove(&key).unwrap_or_default();
        edges.sort_by_key(|edge| edge.to);
        let component_id = component_ids.get(&key.0).copied().unwrap_or(key.0);

        if edges.len() > 1 {
            if let Some(bus_routes) = route_bus_bundle(graph, &edges, options, component_id, &routes) {
                routes.extend(bus_routes);
                continue;
            }
        }

        // A single edge, or a bus that cannot be routed safely, uses the
        // orthogonal edge router as a fallback. The selected ports remain fixed.
        for connection in edges {
            let (Some(a), Some(b)) = (graph.node(connection.from), graph.node(connection.to)) else { continue; };
            let pa = grid_port_on(a.bounds, connection.from_side, options.grid_step);
            let pb = grid_port_on(b.bounds, connection.to_side, options.grid_step);
            let obstacles = build_obstacles(graph, a.id, b.id, options.clearance.max(0.0));
            let Some(mut middle) = shortest_orthogonal_path(pa.escape, pb.escape, &obstacles, &routes, component_id, options) else { continue; };
            let mut points = Vec::with_capacity(middle.len() + 4);
            points.push(pa.point);
            points.push(pa.escape);
            points.append(&mut middle);
            points.push(pb.escape);
            points.push(pb.point);
            simplify(&mut points);
            routes.push(RoutedConnection { connection, component_id, points });
        }
    }

    routes
}

/// Selects one backbone for a set of edges that leave the same node through
/// the same side and belong to the same color group. The backbone is selected
/// globally for the bundle before any branch is committed.
fn route_bus_bundle(
    graph: &Graph,
    edges: &[Connection],
    options: RoutingOptions,
    component_id: u64,
    existing: &[RoutedConnection],
) -> Option<Vec<RoutedConnection>> {
    let first = *edges.first()?;
    let source = graph.node(first.from)?;
    let step = options.grid_step.max(8.0);
    let source_port = grid_port_on(source.bounds, first.from_side, step);
    let vertical_backbone = matches!(first.from_side, Side::Left | Side::Right);
    let direction = match first.from_side {
        Side::Right | Side::Bottom => 1.0,
        Side::Left | Side::Top => -1.0,
    };
    let source_axis = if vertical_backbone { source_port.escape.x } else { source_port.escape.y };

    let mut targets = Vec::with_capacity(edges.len());
    let mut far_axis = source_axis;
    for edge in edges {
        let target = graph.node(edge.to)?;
        let port = grid_port_on(target.bounds, edge.to_side, step);
        let axis = if vertical_backbone { port.escape.x } else { port.escape.y };
        if direction > 0.0 { far_axis = far_axis.max(axis); }
        else { far_axis = far_axis.min(axis); }
        targets.push((*edge, port));
    }

    // Candidate backbones are grid lines between the source and the farthest
    // target, with a small amount of room beyond the target range.
    let start = source_axis + direction * step;
    let end = far_axis + direction * step * 2.0;
    let mut candidates = Vec::new();
    let mut value = start;
    let limit = ((end - start).abs() / step).ceil() as usize + 2;
    for _ in 0..limit.min(512) {
        candidates.push(snap_to_grid(value, step));
        value += direction * step;
        if (direction > 0.0 && value > end + 0.01) || (direction < 0.0 && value < end - 0.01) { break; }
    }
    sort_unique(&mut candidates);
    if candidates.is_empty() { return None; }

    let mut best: Option<(usize, usize, f32, f32, Vec<RoutedConnection>)> = None;
    for backbone_axis in candidates {
        // The source must leave its chosen port in the chosen direction.
        if (backbone_axis - source_axis) * direction < step - 0.01 { continue; }
        let mut candidate_routes = Vec::with_capacity(edges.len());
        let mut total_bends = 0usize;
        let mut total_crossings = 0usize;
        let mut total_length = 0.0f32;
        let mut branch_lengths = Vec::with_capacity(edges.len());
        let mut valid = true;

        for (edge, target_port) in &targets {
            let Some(target) = graph.node(edge.to) else { valid = false; break; };
            let obstacles = build_all_obstacles(graph, options.clearance.max(0.0));
            let trunk_start = if vertical_backbone {
                Point::new(backbone_axis, source_port.escape.y)
            } else {
                Point::new(source_port.escape.x, backbone_axis)
            };
            let branch = if vertical_backbone {
                Point::new(backbone_axis, target_port.escape.y)
            } else {
                Point::new(target_port.escape.x, backbone_axis)
            };
            let mut points = vec![source_port.point, source_port.escape, trunk_start, branch, target_port.escape, target_port.point];
            // Every branch must approach the target from outside its selected
            // port. A backbone behind the port would create an immediate U-turn.
            if !target_port_points_outward(branch, *target_port) {
                valid = false;
                break;
            }
            // The first and last segments intentionally cross their own
            // card borders. Every middle segment must stay outside every card.
            if points.len() >= 4 && !points[1..points.len()-1].windows(2)
                .all(|segment| !segment_hits_obstacle(segment[0], segment[1], &obstacles)) {
                valid = false;
                break;
            }
            simplify(&mut points);

            let bends = bend_count(&points);
            total_bends += bends;
            total_length += path_length(&points);
            branch_lengths.push(if vertical_backbone {
                (target_port.escape.x - backbone_axis).abs()
            } else {
                (target_port.escape.y - backbone_axis).abs()
            });
            for route in existing {
                for a in points.windows(2) {
                    for b in route.points.windows(2) {
                        if segments_cross(a[0], a[1], b[0], b[1]) { total_crossings += 1; }
                    }
                }
            }
            candidate_routes.push(RoutedConnection { connection: *edge, component_id, points });
        }
        if !valid || candidate_routes.len() != edges.len() { continue; }

        // Prefer fewer bends first, then fewer crossings, then shorter total
        // wire length. Symmetry is a final tie-breaker, not a reason to add bends.
        let mean = branch_lengths.iter().sum::<f32>() / branch_lengths.len().max(1) as f32;
        let symmetry = branch_lengths.iter().map(|length| (length - mean).abs()).sum::<f32>();
        let score = (total_bends, total_crossings, total_length, symmetry, candidate_routes);
        let replace = best.as_ref().map(|current| {
            (score.0, score.1, score.2, score.3).partial_cmp(&(current.0, current.1, current.2, current.3)).unwrap_or(std::cmp::Ordering::Equal).is_lt()
        }).unwrap_or(true);
        if replace { best = Some(score); }
    }

    best.map(|best| best.4)
}

fn target_port_points_outward(branch: Point, port: crate::geometry::Port) -> bool {
    let escape = port.escape;
    match port.side {
        Side::Left => branch.x <= escape.x + 0.01,
        Side::Right => branch.x >= escape.x - 0.01,
        Side::Top => branch.y <= escape.y + 0.01,
        Side::Bottom => branch.y >= escape.y - 0.01,
    }
}

fn is_parent_child_edge(_graph: &Graph, _edge: Connection) -> bool { false }

fn route_hierarchy_connections(_graph: &Graph, _component_ids: &HashMap<u64, u64>) -> Vec<RoutedConnection> { Vec::new() }

/// Планирует все точки подключения одновременно. Соседние карточки
/// группируются по стороне, а позиции портов упорядочиваются вдоль стороны.
/// Так связи одного узла веерообразно расходятся, вместо наложения в одной точке.
fn connected_component_ids(graph: &Graph) -> HashMap<u64, u64> {
    let mut result = HashMap::new();
    for node in &graph.nodes {
        if result.contains_key(&node.id) { continue; }
        let root = node.id;
        let mut stack = vec![root];
        result.insert(root, root);
        while let Some(current) = stack.pop() {
            for edge in &graph.connections {
                let next = if edge.from == current { Some(edge.to) }
                    else if edge.to == current { Some(edge.from) } else { None };
                if let Some(next_id) = next {
                    if !result.contains_key(&next_id) {
                        result.insert(next_id, root);
                        stack.push(next_id);
                    }
                }
            }
        }
    }
    result
}

fn snap_to_grid(value: f32, step: f32) -> f32 { (value / step).round() * step }

/// Порт маршрута расположен на границе карточки, а не в центре видимого
/// треугольника. Его координата вдоль стороны привязана к мировой сетке.
pub fn grid_port_on(bounds: crate::geometry::Bounds, side: Side, grid_step: f32) -> crate::geometry::Port {
    let step = grid_step.max(8.0);
    let (point, escape) = match side {
        Side::Left | Side::Right => {
            let min = bounds.top() + step * 0.5;
            let max = bounds.bottom() - step * 0.5;
            let desired = snap_to_grid(bounds.center().y, step).clamp(min, max);
            let x = if side == Side::Left { bounds.left() } else { bounds.right() };
            let out_x = if side == Side::Left { x - step } else { x + step };
            (Point::new(x, desired), Point::new(snap_to_grid(out_x, step), desired))
        }
        Side::Top | Side::Bottom => {
            let min = bounds.left() + step * 0.5;
            let max = bounds.right() - step * 0.5;
            let desired = snap_to_grid(bounds.center().x, step).clamp(min, max);
            let y = if side == Side::Top { bounds.top() } else { bounds.bottom() };
            let out_y = if side == Side::Top { y - step } else { y + step };
            (Point::new(desired, y), Point::new(desired, snap_to_grid(out_y, step)))
        }
    };
    crate::geometry::Port { point, escape, side }
}


fn build_all_obstacles(graph: &Graph, clearance: f32) -> Vec<Obstacle> {
    graph.nodes.iter().map(|node| Obstacle {
        left: node.bounds.left() - clearance,
        right: node.bounds.right() + clearance,
        top: node.bounds.top() - clearance,
        bottom: node.bounds.bottom() + clearance,
    }).collect()
}

fn build_obstacles(graph: &Graph, source: u64, target: u64, clearance: f32) -> Vec<Obstacle> {
    graph.nodes.iter().filter(|n| n.id != source && n.id != target).map(|n| Obstacle {
        left: n.bounds.left() - clearance,
        right: n.bounds.right() + clearance,
        top: n.bounds.top() - clearance,
        bottom: n.bounds.bottom() + clearance,
    }).collect()
}

fn side_id(side: Side) -> u8 {
    match side { Side::Left => 0, Side::Right => 1, Side::Top => 2, Side::Bottom => 3 }
}

/// Поиск кратчайшего ортогонального пути на координатной сетке,
/// образованной портами и границами препятствий.
fn shortest_orthogonal_path(
    start: Point,
    goal: Point,
    obstacles: &[Obstacle],
    existing: &[RoutedConnection],
    component_id: u64,
    options: RoutingOptions,
) -> Option<Vec<Point>> {
    let mut xs = vec![start.x, goal.x];
    let mut ys = vec![start.y, goal.y];
    let margin = options.lane_gap.max(12.0);
    for obstacle in obstacles {
        xs.extend([obstacle.left - margin, obstacle.left, obstacle.right, obstacle.right + margin]);
        ys.extend([obstacle.top - margin, obstacle.top, obstacle.bottom, obstacle.bottom + margin]);
    }
    // Добавляем альтернативные коридоры вокруг уже построенных маршрутов.
    // Без этих координат поиск мог лишь штрафовать существующие линии,
    // но физически не имел возможности обойти их по соседней полосе.
    for route in existing {
        for segment in route.points.windows(2) {
            let a = segment[0];
            let b = segment[1];
            if is_horizontal(a, b) {
                ys.extend([a.y - margin, a.y + margin]);
                xs.extend([a.x, b.x]);
            } else {
                xs.extend([a.x - margin, a.x + margin]);
                ys.extend([a.y, b.y]);
            }
        }
    }
    // Все коридоры маршрута лежат на мировых линиях сетки.
    let grid = options.grid_step.max(8.0);
    for x in &mut xs { *x = snap_to_grid(*x, grid); }
    for y in &mut ys { *y = snap_to_grid(*y, grid); }
    sort_unique(&mut xs);
    sort_unique(&mut ys);

    let width = xs.len();
    let height = ys.len();
    if width == 0 || height == 0 { return None; }
    let start_ix = nearest_index(&xs, start.x);
    let start_iy = nearest_index(&ys, start.y);
    let goal_ix = nearest_index(&xs, goal.x);
    let goal_iy = nearest_index(&ys, goal.y);
    let start_node = start_iy * width + start_ix;
    let goal_node = goal_iy * width + goal_ix;
    let node_count = width * height;

    let mut blocked = vec![false; node_count];
    for iy in 0..height {
        for ix in 0..width {
            let p = Point::new(xs[ix], ys[iy]);
            if obstacles.iter().any(|o| point_inside(p, *o)) {
                blocked[iy * width + ix] = true;
            }
        }
    }
    blocked[start_node] = false;
    blocked[goal_node] = false;

    // Направление: 0 = ещё нет, 1 = горизонталь, 2 = вертикаль.
    let state_count = node_count * 3;
    let mut distances = vec![u64::MAX; state_count];
    let mut previous = vec![usize::MAX; state_count];
    let initial = start_node * 3;
    distances[initial] = 0;
    let mut heap = BinaryHeap::new();
    heap.push(Reverse((0_u64, initial)));

    while let Some(Reverse((cost, state))) = heap.pop() {
        if cost != distances[state] { continue; }
        let node = state / 3;
        let direction = state % 3;
        if node == goal_node {
            let mut chain = Vec::new();
            let mut cursor = state;
            loop {
                let n = cursor / 3;
                chain.push(Point::new(xs[n % width], ys[n / width]));
                if cursor == initial { break; }
                cursor = previous[cursor];
                if cursor == usize::MAX { return None; }
            }
            chain.reverse();
            simplify(&mut chain);
            return Some(chain);
        }

        let ix = node % width;
        let iy = node / width;
        let neighbors = [
            if ix > 0 { Some((node - 1, 1, xs[ix] - xs[ix - 1])) } else { None },
            if ix + 1 < width { Some((node + 1, 1, xs[ix + 1] - xs[ix])) } else { None },
            if iy > 0 { Some((node - width, 2, ys[iy] - ys[iy - 1])) } else { None },
            if iy + 1 < height { Some((node + width, 2, ys[iy + 1] - ys[iy])) } else { None },
        ];

        let from = Point::new(xs[ix], ys[iy]);
        for (next, next_dir, length) in neighbors.into_iter().flatten() {
            if blocked[next] { continue; }
            let next_ix = next % width;
            let next_iy = next / width;
            let to = Point::new(xs[next_ix], ys[next_iy]);
            if segment_hits_obstacle(from, to, obstacles) { continue; }

            // Приоритет маршрутизации: минимум поворотов -> короткая длина ->
            // меньше пересечений. Большой bend_penalty делает лишний поворот
            // дороже заметного обхода по прямому коридору.
            let bend = if direction != 0 && direction != next_dir {
                options.bend_penalty.max(10_000.0)
            } else { 0.0 };
            let (conflict, shared) = segment_conflict_cost(from, to, existing, component_id, options.crossing_penalty, options.lane_gap);
            // Внутри одной связной компоненты допускаем общие магистрали.
            // Совпадающий участок становится дешевле отдельного обхода, поэтому
            // маршруты могут сходиться в одну линию, разветвляться и снова сливаться.
            // Общий участок считается общей инфраструктурой: после его
            // прокладки следующая связь использует его почти бесплатно.
            // Это создаёт настоящие магистрали с развилками и повторными слияниями.
            let effective_length = (length.abs() - shared * 0.94).max(length.abs() * 0.06);
            let step_cost = ((effective_length + bend + conflict) * 1000.0).max(0.0) as u64;
            let next_state = next * 3 + next_dir;
            let new_cost = cost.saturating_add(step_cost);
            if new_cost < distances[next_state] {
                distances[next_state] = new_cost;
                previous[next_state] = state;
                heap.push(Reverse((new_cost, next_state)));
            }
        }
    }
    None
}

fn sort_unique(values: &mut Vec<f32>) {
    values.retain(|v| v.is_finite());
    values.sort_by(|a, b| a.total_cmp(b));
    values.dedup_by(|a, b| (*a - *b).abs() < 0.01);
}

fn nearest_index(values: &[f32], target: f32) -> usize {
    values.iter().enumerate().min_by(|(_, a), (_, b)| {
        (*a - target).abs().total_cmp(&(*b - target).abs())
    }).map(|(i, _)| i).unwrap_or(0)
}

fn point_inside(p: Point, o: Obstacle) -> bool {
    p.x > o.left && p.x < o.right && p.y > o.top && p.y < o.bottom
}

fn segment_hits_obstacle(a: Point, b: Point, obstacles: &[Obstacle]) -> bool {
    for o in obstacles {
        if (a.x - b.x).abs() < 0.01 {
            if a.x > o.left && a.x < o.right
                && a.y.max(b.y) > o.top && a.y.min(b.y) < o.bottom { return true; }
        } else if (a.y - b.y).abs() < 0.01 {
            if a.y > o.top && a.y < o.bottom
                && a.x.max(b.x) > o.left && a.x.min(b.x) < o.right { return true; }
        } else { return true; }
    }
    false
}

fn segment_conflict_cost(
    a: Point,
    b: Point,
    existing: &[RoutedConnection],
    component_id: u64,
    crossing_penalty: f32,
    lane_gap: f32,
) -> (f32, f32) {
    let mut cost = 0.0;
    let mut shared_length = 0.0;
    for route in existing {
        for segment in route.points.windows(2) {
            let c = segment[0];
            let d = segment[1];
            if segments_cross(a, b, c, d) {
                if route.component_id == component_id { cost += crossing_penalty; }
                continue;
            }
            if route.component_id == component_id {
                // Только логически связанные узлы могут пользоваться общей магистралью.
                shared_length += collinear_overlap_length(a, b, c, d);
            } else {
                // Разные цветовые группы полностью независимы: не штрафуем
                // пересечения, параллельность и совпадение координат маршрутов.
            }
        }
    }
    (cost, shared_length)
}

fn is_horizontal(a: Point, b: Point) -> bool {
    (a.y - b.y).abs() < 0.01
}

fn collinear_overlap_length(a: Point, b: Point, c: Point, d: Point) -> f32 {
    let ah = is_horizontal(a, b);
    let ch = is_horizontal(c, d);
    if ah != ch { return 0.0; }
    let same_line = if ah { (a.y - c.y).abs() < 0.01 } else { (a.x - c.x).abs() < 0.01 };
    if !same_line { return 0.0; }
    let (a0, a1, c0, c1) = if ah {
        (a.x.min(b.x), a.x.max(b.x), c.x.min(d.x), c.x.max(d.x))
    } else {
        (a.y.min(b.y), a.y.max(b.y), c.y.min(d.y), c.y.max(d.y))
    };
    (a1.min(c1) - a0.max(c0)).max(0.0)
}

fn collinear_overlap_cost(a: Point, b: Point, c: Point, d: Point, lane_gap: f32) -> f32 {
    let ah = is_horizontal(a, b);
    let ch = is_horizontal(c, d);
    if ah != ch { return 0.0; }
    let same_line = if ah { (a.y - c.y).abs() < 0.01 } else { (a.x - c.x).abs() < 0.01 };
    if !same_line { return 0.0; }
    let (a0, a1, c0, c1) = if ah {
        (a.x.min(b.x), a.x.max(b.x), c.x.min(d.x), c.x.max(d.x))
    } else {
        (a.y.min(b.y), a.y.max(b.y), c.y.min(d.y), c.y.max(d.y))
    };
    let overlap = (a1.min(c1) - a0.max(c0)).max(0.0);
    if overlap <= 0.01 { 0.0 } else { overlap * (lane_gap.max(12.0) * 5.0) }
}

fn parallel_proximity_cost(a: Point, b: Point, c: Point, d: Point, lane_gap: f32) -> f32 {
    let ah = is_horizontal(a, b);
    let ch = is_horizontal(c, d);
    if ah != ch { return 0.0; }
    let gap = if ah { (a.y - c.y).abs() } else { (a.x - c.x).abs() };
    if gap < 0.01 || gap >= lane_gap.max(16.0) { return 0.0; }
    let (a0, a1, c0, c1) = if ah {
        (a.x.min(b.x), a.x.max(b.x), c.x.min(d.x), c.x.max(d.x))
    } else {
        (a.y.min(b.y), a.y.max(b.y), c.y.min(d.y), c.y.max(d.y))
    };
    let shared_span = (a1.min(c1) - a0.max(c0)).max(0.0);
    if shared_span <= 0.01 { return 0.0; }
    // Smoothly penalize routes that visually read as a single thick line.
    shared_span * (lane_gap.max(16.0) - gap) * 2.0
}

fn segments_cross(a: Point, b: Point, c: Point, d: Point) -> bool {
    let ab_h = is_horizontal(a, b);
    let cd_h = is_horizontal(c, d);
    if ab_h == cd_h { return false; }
    let (h1, h2, v1, v2) = if ab_h { (a, b, c, d) } else { (c, d, a, b) };
    let x = v1.x;
    let y = h1.y;
    // Включаем касание внутренней части сегмента: Т-образные стыки
    // между независимыми связями визуально воспринимаются как ложное соединение.
    x >= h1.x.min(h2.x) - 0.01 && x <= h1.x.max(h2.x) + 0.01
        && y >= v1.y.min(v2.y) - 0.01 && y <= v1.y.max(v2.y) + 0.01
}

fn simplify(path: &mut Vec<Point>) {
    path.dedup_by(|a, b| (a.x - b.x).abs() < 0.01 && (a.y - b.y).abs() < 0.01);
    if path.len() < 3 { return; }
    let mut out = vec![path[0]];
    for i in 1..path.len() - 1 {
        let a = *out.last().unwrap();
        let b = path[i];
        let c = path[i + 1];
        let same_vertical = (a.x - b.x).abs() < 0.01 && (b.x - c.x).abs() < 0.01;
        let same_horizontal = (a.y - b.y).abs() < 0.01 && (b.y - c.y).abs() < 0.01;
        if !same_vertical && !same_horizontal { out.push(b); }
    }
    out.push(*path.last().unwrap());
    *path = out;
}

fn path_length(points: &[Point]) -> f32 {
    points.windows(2).map(|w| w[0].distance(w[1])).sum()
}

fn bend_count(points: &[Point]) -> usize { points.len().saturating_sub(2) }
