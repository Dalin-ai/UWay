use std::collections::{HashMap, VecDeque};
use crate::{geometry::Bounds, model::Graph};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LayoutDirection { TopToBottom, LeftToRight }

#[derive(Clone, Copy, Debug)]
pub struct LayoutOptions { pub direction: LayoutDirection, pub level_gap: f32, pub node_gap: f32, pub margin: f32 }
impl Default for LayoutOptions { fn default() -> Self { Self { direction: LayoutDirection::TopToBottom, level_gap: 120.0, node_gap: 56.0, margin: 40.0 } } }

/// Раскладывает граф по уровням. Логические связи не изменяются.
/// При наличии циклов оставшиеся вершины помещаются на следующий доступный уровень.
pub fn apply_hierarchical(graph: &mut Graph, options: LayoutOptions) {
    if graph.nodes.is_empty() { return; }
    let Some(root) = graph.root_id() else { return; };
    let mut children: HashMap<u64, Vec<u64>> = HashMap::new();
    for node in &graph.nodes {
        if let Some(parent) = node.parent_id { children.entry(parent).or_default().push(node.id); }
    }
    for ids in children.values_mut() { ids.sort_unstable(); }
    let mut levels: Vec<Vec<u64>> = vec![vec![root]];
    let mut seen = std::collections::HashSet::new(); seen.insert(root);
    let mut cursor = 0;
    while cursor < levels.len() {
        let current = levels[cursor].clone();
        let mut next = Vec::new();
        for id in current { if let Some(kids) = children.get(&id) { for child in kids { if seen.insert(*child) { next.push(*child); } } } }
        if !next.is_empty() { levels.push(next); }
        cursor += 1;
    }
    // Orphaned/corrupt references are kept visible as a final independent level.
    let mut orphaned: Vec<u64> = graph.nodes.iter().map(|n| n.id).filter(|id| !seen.contains(id)).collect();
    orphaned.sort_unstable(); if !orphaned.is_empty() { levels.push(orphaned); }
    let mut primary = options.margin;
    for ids in levels {
        let primary_size = ids.iter().filter_map(|id| graph.node(*id)).map(|n| match options.direction { LayoutDirection::TopToBottom => n.bounds.height, LayoutDirection::LeftToRight => n.bounds.width }).fold(0.0_f32, f32::max);
        let mut cross = options.margin;
        for id in ids {
            if let Some(node) = graph.node_mut(id) {
                match options.direction {
                    LayoutDirection::TopToBottom => { node.bounds.x = cross; node.bounds.y = primary; cross += node.bounds.width + options.node_gap; }
                    LayoutDirection::LeftToRight => { node.bounds.x = primary; node.bounds.y = cross; cross += node.bounds.height + options.node_gap; }
                }
            }
        }
        primary += primary_size + options.level_gap;
    }
}

pub fn bounds_of_graph(graph: &Graph) -> Option<Bounds> {
    let first = graph.nodes.first()?; let mut l=first.bounds.left(); let mut t=first.bounds.top(); let mut r=first.bounds.right(); let mut b=first.bounds.bottom();
    for n in &graph.nodes { l=l.min(n.bounds.left()); t=t.min(n.bounds.top()); r=r.max(n.bounds.right()); b=b.max(n.bounds.bottom()); }
    Some(Bounds::new(l,t,r-l,b-t))
}
