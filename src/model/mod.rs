use crate::geometry::{Bounds, Point};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum NodeStatus {
    NotStarted,
    InProgress,
    Completed,
}

impl NodeStatus {
    pub fn label(self) -> &'static str {
        match self {
            Self::NotStarted => "В планах",
            Self::InProgress => "В работе",
            Self::Completed => "Готово",
        }
    }
    pub fn color(self) -> egui::Color32 {
        match self {
            Self::NotStarted => egui::Color32::from_rgb(248, 116, 112),
            Self::InProgress => egui::Color32::from_rgb(255, 188, 51),
            Self::Completed => egui::Color32::from_rgb(62, 224, 169),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Details {
    pub tasks: Vec<(bool, String)>,
    pub due: String,
    pub priority: usize,
    pub files: Vec<(String, std::sync::Arc<str>)>,
    pub links: Vec<String>,
    pub jump: Option<String>,
    pub area: Option<(String, egui::Color32)>,
    pub folded: bool,
    pub nested: Option<std::sync::Arc<Graph>>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Caption {
    pub key: ConnectionKey,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Node {
    #[serde(default)]
    pub details: Details,
    pub id: u64,
    pub title: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub expanded: bool,
    #[serde(default)]
    pub compact_width: f32,
    #[serde(default)]
    pub compact_height: f32,
    pub status: NodeStatus,
    pub bounds: Bounds,
    pub parent_id: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ConnectionKey {
    pub from: u64,
    pub to: u64,
    pub group_id: u64,
}

impl From<Connection> for ConnectionKey {
    fn from(connection: Connection) -> Self {
        Self {
            from: connection.from,
            to: connection.to,
            group_id: connection.group_id,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct Connection {
    pub from: u64,
    pub to: u64,
    pub group_id: u64,
    pub reversed: bool,
    pub from_side: crate::geometry::Side,
    pub to_side: crate::geometry::Side,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ColorGroup {
    pub id: u64,
    pub name: String,
    pub color: egui::Color32,
}

impl Default for ColorGroup {
    fn default() -> Self {
        Self {
            id: 0,
            name: "Бирюзовый".into(),
            color: egui::Color32::from_rgb(0, 210, 220),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Graph {
    #[serde(default)]
    pub captions: Vec<Caption>,
    #[serde(default)]
    pub uid: String,
    pub nodes: Vec<Node>,
    pub connections: Vec<Connection>,
    pub next_node_id: u64,
    pub color_groups: Vec<ColorGroup>,
    pub next_group_id: u64,
    /// Ручные маршруты, зафиксированные пользователем перетаскиванием сегментов.
    #[serde(with = "manual_routes_serde")]
    pub manual_routes: HashMap<ConnectionKey, Vec<Point>>,
}

mod manual_routes_serde {
    use super::{ConnectionKey, Point};
    use serde::{Deserialize, Deserializer, Serialize, Serializer};
    use std::collections::HashMap;

    pub fn serialize<S>(
        value: &HashMap<ConnectionKey, Vec<Point>>,
        serializer: S,
    ) -> Result<S::Ok, S::Error>
    where
        S: Serializer,
    {
        value
            .iter()
            .map(|(key, points)| (*key, points.clone()))
            .collect::<Vec<_>>()
            .serialize(serializer)
    }

    pub fn deserialize<'de, D>(
        deserializer: D,
    ) -> Result<HashMap<ConnectionKey, Vec<Point>>, D::Error>
    where
        D: Deserializer<'de>,
    {
        let entries = Vec::<(ConnectionKey, Vec<Point>)>::deserialize(deserializer)?;
        Ok(entries.into_iter().collect())
    }
}

impl Default for Graph {
    fn default() -> Self {
        Self {
            captions: Vec::new(),
            uid: String::new(),
            nodes: Vec::new(),
            connections: Vec::new(),
            next_node_id: 1,
            color_groups: vec![ColorGroup::default()],
            next_group_id: 1,
            manual_routes: HashMap::new(),
        }
    }
}

impl Graph {
    pub fn root_id(&self) -> Option<u64> {
        self.nodes.first().map(|n| n.id)
    }
    pub fn add_node(&mut self, x: f32, y: f32) -> u64 {
        let id = self.next_node_id;
        self.next_node_id += 1;
        let parent_id = self.root_id();
        self.nodes.push(Node {
            details: Details::default(),
            id,
            title: "Новая карточка".into(),
            description: String::new(),
            expanded: false,
            compact_width: 320.0,
            compact_height: 208.0,
            status: NodeStatus::NotStarted,
            bounds: Bounds::new(x, y, 320.0, 208.0),
            parent_id,
        });
        id
    }
    pub fn is_descendant(&self, candidate: u64, ancestor: u64) -> bool {
        let mut current = self.node(candidate).and_then(|n| n.parent_id);
        let mut guard = 0usize;
        while let Some(id) = current {
            if id == ancestor {
                return true;
            }
            current = self.node(id).and_then(|n| n.parent_id);
            guard += 1;
            if guard > self.nodes.len() {
                break;
            }
        }
        false
    }
    pub fn set_parent(&mut self, child: u64, parent: u64) -> bool {
        if child == parent
            || self.node(child).is_none()
            || self.node(parent).is_none()
            || self.is_descendant(parent, child)
        {
            return false;
        }
        if let Some(node) = self.node_mut(child) {
            node.parent_id = Some(parent);
            return true;
        }
        false
    }
    pub fn numbering(&self) -> std::collections::HashMap<u64, String> {
        fn visit(
            graph: &Graph,
            id: u64,
            prefix: String,
            out: &mut std::collections::HashMap<u64, String>,
            depth: usize,
        ) {
            if depth > graph.nodes.len() {
                return;
            }
            out.insert(id, prefix.clone());
            let mut children: Vec<u64> = graph
                .nodes
                .iter()
                .filter(|n| n.parent_id == Some(id))
                .map(|n| n.id)
                .collect();
            children.sort_unstable();
            for (i, child) in children.into_iter().enumerate() {
                visit(
                    graph,
                    child,
                    format!("{}.{}", prefix, i + 1),
                    out,
                    depth + 1,
                );
            }
        }
        let mut out = std::collections::HashMap::new();
        if let Some(root) = self.root_id() {
            visit(self, root, "1".into(), &mut out, 0);
        }
        out
    }
    pub fn node(&self, id: u64) -> Option<&Node> {
        self.nodes.iter().find(|n| n.id == id)
    }
    pub fn node_mut(&mut self, id: u64) -> Option<&mut Node> {
        self.nodes.iter_mut().find(|n| n.id == id)
    }
    pub fn connect(
        &mut self,
        from: u64,
        to: u64,
        group_id: u64,
        from_side: crate::geometry::Side,
        to_side: crate::geometry::Side,
    ) {
        if from == to || self.node(from).is_none() || self.node(to).is_none() {
            return;
        }
        if !self.connections.iter().any(|c| {
            ((c.from == from && c.to == to) || (c.from == to && c.to == from))
                && c.group_id == group_id
        }) {
            self.connections.push(Connection {
                from,
                to,
                group_id,
                reversed: false,
                from_side,
                to_side,
            });
        }
    }
    pub fn add_color_group(&mut self, color: egui::Color32) -> Option<u64> {
        if self.color_groups.iter().any(|g| g.color == color) {
            return None;
        }
        let id = self.next_group_id;
        self.next_group_id += 1;
        let name = format!("Группа {}", id + 1);
        self.color_groups.push(ColorGroup { id, name, color });
        Some(id)
    }
    pub fn group_color(&self, id: u64) -> egui::Color32 {
        self.color_groups
            .iter()
            .find(|g| g.id == id)
            .map(|g| g.color)
            .unwrap_or(egui::Color32::from_rgb(0, 210, 220))
    }
    pub fn delete_node(&mut self, id: u64) {
        self.captions.retain(|c| c.key.from != id && c.key.to != id);
        let replacement = self.node(id).and_then(|n| n.parent_id);
        for node in &mut self.nodes {
            if node.parent_id == Some(id) {
                node.parent_id = replacement;
            }
        }
        self.nodes.retain(|n| n.id != id);
        self.connections.retain(|c| c.from != id && c.to != id);
        self.manual_routes
            .retain(|key, _| key.from != id && key.to != id);
        if let Some(root) = self.root_id() {
            if let Some(n) = self.node_mut(root) {
                n.parent_id = None;
            }
        }
    }
}
