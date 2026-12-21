use egui::{Pos2, Rect, Vec2};
use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const fn new(x: f32, y: f32) -> Self { Self { x, y } }
    pub fn to_pos2(self) -> Pos2 { Pos2::new(self.x, self.y) }
    pub fn distance(self, other: Self) -> f32 { (self.x - other.x).abs() + (self.y - other.y).abs() }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Bounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Bounds {
    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width: width.max(80.0), height: height.max(56.0) }
    }
    pub fn left(self) -> f32 { self.x }
    pub fn right(self) -> f32 { self.x + self.width }
    pub fn top(self) -> f32 { self.y }
    pub fn bottom(self) -> f32 { self.y + self.height }
    pub fn center(self) -> Point { Point::new(self.x + self.width * 0.5, self.y + self.height * 0.5) }
    pub fn rect(self) -> Rect { Rect::from_min_size(Pos2::new(self.x, self.y), Vec2::new(self.width, self.height)) }
    pub fn intersects(self, other: Self, padding: f32) -> bool {
        self.left() < other.right() + padding && self.right() + padding > other.left()
            && self.top() < other.bottom() + padding && self.bottom() + padding > other.top()
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum Side { Left, Right, Top, Bottom }

#[derive(Clone, Copy, Debug)]
pub struct Port { pub point: Point, pub escape: Point, pub side: Side }

pub fn port_on(bounds: Bounds, side: Side, offset: f32) -> Port {
    let t = offset.clamp(0.18, 0.82);
    let (point, escape) = match side {
        Side::Left => (Point::new(bounds.left(), bounds.top() + bounds.height*t), Point::new(bounds.left()-24.0, bounds.top()+bounds.height*t)),
        Side::Right => (Point::new(bounds.right(), bounds.top()+bounds.height*t), Point::new(bounds.right()+24.0, bounds.top()+bounds.height*t)),
        Side::Top => (Point::new(bounds.left()+bounds.width*t, bounds.top()), Point::new(bounds.left()+bounds.width*t, bounds.top()-24.0)),
        Side::Bottom => (Point::new(bounds.left()+bounds.width*t, bounds.bottom()), Point::new(bounds.left()+bounds.width*t, bounds.bottom()+24.0)),
    };
    Port { point, escape, side }
}
