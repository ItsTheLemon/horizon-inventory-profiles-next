//! What the overlays paint, noted first and drawn afterwards: the game lends either itself or its canvas.

use mod_api::DrawContext;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sprite {
    pub texture: &'static str,
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}
impl Sprite {
    pub const fn new(texture: &'static str, x: i32, y: i32, w: i32, h: i32) -> Sprite {
        Sprite { texture, x, y, w, h }
    }
    /// The sprite `x` to the right and `y` down of this one in its sheet
    pub const fn step(self, x: i32, y: i32) -> Sprite {
        Sprite { x: self.x + x * self.w, y: self.y + y * self.h, ..self }
    }
}
pub const OVERLAY: &str = "inventoryprofilesnext:gui/overlay_new";
pub const BUTTONS: &str = "inventoryprofilesnext:gui/gui_buttons";
pub const WIDGETS: &str = "inventoryprofilesnext:gui/widgets";

pub enum Op {
    Fill([i32; 4], u32),
    Gradient([i32; 4], u32, u32),
    Sprite(Sprite, [i32; 4]),
    Text(String, [i32; 2], u32, bool),
    Nine(&'static str, [i32; 4], u32),
    Clip([i32; 4]),
    Unclip,
}
#[derive(Default)]
pub struct Canvas {
    pub ops: Vec<Op>,
}
impl Canvas {
    /// Left, top, right, bottom
    pub fn fill(&mut self, x1: i32, y1: i32, x2: i32, y2: i32, color: u32) {
        self.ops.push(Op::Fill([x1, y1, x2 - x1, y2 - y1], color));
    }
    pub fn gradient(&mut self, x: i32, y: i32, w: i32, h: i32, top: u32, bottom: u32) {
        self.ops.push(Op::Gradient([x, y, w, h], top, bottom));
    }
    pub fn outline(&mut self, x: i32, y: i32, w: i32, h: i32, color: u32) {
        self.fill(x, y, x + w, y + 1, color);
        self.fill(x, y + h - 1, x + w, y + h, color);
        self.fill(x, y + 1, x + 1, y + h - 1, color);
        self.fill(x + w - 1, y + 1, x + w, y + h - 1, color);
    }
    pub fn sprite(&mut self, s: Sprite, x: i32, y: i32) {
        self.ops.push(Op::Sprite(s, [x, y, s.w, s.h]));
    }
    pub fn sprite_centered(&mut self, s: Sprite, x: i32, y: i32) {
        self.sprite(s, x - s.w / 2, y - s.h / 2);
    }
    pub fn text(&mut self, text: impl Into<String>, x: i32, y: i32, color: u32, shadow: bool) {
        self.ops.push(Op::Text(text.into(), [x, y], color, shadow));
    }
    pub fn play(&self, draw: &mut dyn DrawContext) {
        let f = |r: &[i32; 4]| r.map(|v| v as f32);
        for op in &self.ops {
            match op {
                Op::Fill(r, c) => draw.fill(f(r), *c),
                Op::Gradient(r, a, b) => draw.fill_gradient(f(r), *a, *b),
                Op::Sprite(s, r) => {
                    draw.sprite(s.texture, [s.x, s.y, s.w, s.h].map(|v| v as f32), f(r), None);
                }
                Op::Text(t, at, c, shadow) => draw.text(t, at.map(|v| v as f32), *c, *shadow),
                Op::Nine(s, r, c) => {
                    draw.gui_nine_slice(&format!("gui/sprites/{}", s.trim_start_matches("minecraft:")), f(r), *c);
                }
                Op::Clip(r) => {
                    draw.push_clip(f(r));
                }
                Op::Unclip => {
                    draw.pop_clip();
                }
            }
        }
    }
}
