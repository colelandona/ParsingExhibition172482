//! Small immediate-mode UI helpers shared by both modes.

use macroquad::prelude::*;

pub const W: f32 = 1280.0;
pub const H: f32 = 720.0;

pub fn draw_text_centered(text: &str, cx: f32, cy: f32, size: f32, color: Color) {
    let d = measure_text(text, None, size as u16, 1.0);
    draw_text(text, cx - d.width / 2.0, cy + d.offset_y / 2.0, size, color);
}

pub fn fit_size(text: &str, max_w: f32, base: f32) -> f32 {
    let d = measure_text(text, None, base as u16, 1.0);
    if d.width > max_w {
        base * max_w / d.width
    } else {
        base
    }
}

pub fn rect_contains(x: f32, y: f32, w: f32, h: f32, p: Vec2) -> bool {
    p.x >= x && p.x <= x + w && p.y >= y && p.y <= y + h
}

/// Draws a button and returns true on the frame it is clicked.
pub fn button(x: f32, y: f32, w: f32, h: f32, label: &str, active: bool) -> bool {
    let hover = rect_contains(x, y, w, h, mouse_pos());
    let bg = if active {
        Color::from_rgba(60, 110, 70, 255)
    } else if hover {
        Color::from_rgba(62, 62, 86, 255)
    } else {
        Color::from_rgba(40, 40, 56, 255)
    };
    draw_rectangle(x, y, w, h, bg);
    draw_rectangle_lines(x, y, w, h, 1.5, GRAY);
    let size = fit_size(label, w - 10.0, 24.0);
    draw_text_centered(label, x + w / 2.0, y + h / 2.0, size, WHITE);
    hover && is_mouse_button_pressed(MouseButton::Left)
}

/// Greedy word wrap using the real font metrics.
pub fn wrap_words(text: &str, max_w: f32, size: f32) -> Vec<String> {
    let mut lines = Vec::new();
    let mut cur = String::new();
    for word in text.split_whitespace() {
        let trial = if cur.is_empty() { word.to_string() } else { format!("{cur} {word}") };
        if !cur.is_empty() && measure_text(&trial, None, size as u16, 1.0).width > max_w {
            lines.push(std::mem::take(&mut cur));
            cur = word.to_string();
        } else {
            cur = trial;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

/// Key auto-repeat (macroquad only reports the initial press).
pub struct KeyRepeat {
    // (key, time held, time of next repeat)
    held: Vec<(KeyCode, f32, f32)>,
}

impl KeyRepeat {
    pub fn new() -> Self {
        KeyRepeat { held: Vec::new() }
    }

    pub fn fire(&mut self, key: KeyCode, dt: f32) -> bool {
        if !is_key_down(key) {
            self.held.retain(|h| h.0 != key);
            return false;
        }
        if is_key_pressed(key) {
            self.held.retain(|h| h.0 != key);
            self.held.push((key, 0.0, 0.4));
            return true;
        }
        if let Some(h) = self.held.iter_mut().find(|h| h.0 == key) {
            h.1 += dt;
            if h.1 >= h.2 {
                h.2 += 0.035;
                return true;
            }
        }
        false
    }
}

/// True for characters that should be inserted into a text field.
/// Rejects control characters and the private-use code points that some
/// platforms (notably macOS) report for arrow keys, Home/End, Delete, F-keys...
pub fn is_typable(c: char) -> bool {
    !c.is_control() && !('\u{E000}'..='\u{F8FF}').contains(&c)
}

/// Scale from the fixed 1280x720 layout to the real window / canvas.
pub fn view_scale() -> f32 {
    (screen_width() / W).min(screen_height() / H)
}

/// Draw everything in the fixed 1280x720 coordinate system, letterboxed
/// and centred in whatever size the window or browser canvas happens to be.
pub fn set_virtual_camera() {
    let s = view_scale();
    set_camera(&Camera2D {
        zoom: vec2(2.0 * s / screen_width(), 2.0 * s / screen_height()),
        target: vec2(W / 2.0, H / 2.0),
        ..Default::default()
    });
}

/// Mouse position converted into the fixed 1280x720 coordinate system.
pub fn mouse_pos() -> Vec2 {
    let s = view_scale();
    let (mx, my) = mouse_position();
    vec2((mx - screen_width() / 2.0) / s + W / 2.0, (my - screen_height() / 2.0) / s + H / 2.0)
}
