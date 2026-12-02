//! Shunting-yard mode.
//!
//! Controls: Space/Right step, Left/Backspace back, A auto-play,
//! Up/Down speed, R reset, Home/End jump, E edit the expression.
//! (Everything is also clickable with the buttons along the bottom.)

use crate::algo::{self, build_events, tokenize, Event, Kind, ParseError};
use crate::ui::*;
use macroquad::prelude::*;

pub const DEFAULT_EXPR: &str = "3 + 4 * 2 / ( 1 - 5 ) ^ 2 ^ 3";
const INPUT_Y: f32 = 130.0;
const OUT_Y: f32 = 300.0;
const OUT_X0: f32 = 70.0;
const STACK_X: f32 = 170.0;
const STACK_BASE: f32 = 640.0;
const SLOT_H: f32 = 48.0;
const TOK_H: f32 = 40.0;

#[derive(Clone, Copy, PartialEq)]
enum Loc {
    Input,
    Stack(usize),
    Output(usize),
    Gone,
}

pub struct App {
    expr: String,
    tokens: Vec<String>,
    events: Vec<Event>,
    cursor: usize, // number of events applied so far

    // animation state (one entry per input token)
    pos: Vec<Vec2>,
    alpha: Vec<f32>,
    pointer: Vec2,
    pointer_alpha: f32,

    // layout
    sp: f32, // horizontal spacing between tokens
    tw: f32, // token width

    // controls
    auto: bool,
    timer: f32,
    interval: f32,
    editing: bool,
    field: String,
    error: Option<String>,
}

fn token_color(t: &str) -> Color {
    if algo::prec(t).is_some() {
        Color::from_rgba(255, 166, 64, 255)
    } else if t == "(" || t == ")" {
        Color::from_rgba(160, 160, 175, 255)
    } else {
        Color::from_rgba(88, 166, 255, 255)
    }
}

impl App {
    pub fn new(expr: &str) -> Result<App, ParseError> {
        let tokens = tokenize(expr)?;
        let events = build_events(&tokens)?;
        let n = tokens.len();
        let sp = 66.0_f32.min((W - 140.0) / n as f32);
        let tw = (sp - 8.0).min(58.0);
        let mut app = App {
            expr: expr.to_string(),
            tokens,
            events,
            cursor: 0,
            pos: Vec::new(),
            alpha: vec![1.0; n],
            pointer: vec2(W / 2.0, INPUT_Y + 36.0),
            pointer_alpha: 0.0,
            sp,
            tw,
            auto: false,
            timer: 0.0,
            interval: 0.9,
            editing: false,
            field: expr.to_string(),
            error: None,
        };
        app.pos = (0..n).map(|i| app.input_pos(i)).collect();
        Ok(app)
    }

    // ---- layout ----------------------------------------------------------

    fn input_pos(&self, i: usize) -> Vec2 {
        let n = self.tokens.len() as f32;
        let total = (n - 1.0) * self.sp;
        vec2(W / 2.0 - total / 2.0 + i as f32 * self.sp, INPUT_Y)
    }

    fn out_pos(&self, k: usize) -> Vec2 {
        vec2(OUT_X0 + self.tw / 2.0 + k as f32 * self.sp, OUT_Y)
    }

    fn stack_pos(&self, k: usize) -> Vec2 {
        vec2(STACK_X, STACK_BASE - SLOT_H / 2.0 - 4.0 - k as f32 * SLOT_H)
    }

    // ---- state derived from the cursor ------------------------------------

    /// Where every token is after applying the first `cursor` events.
    /// Because state is a pure function of the cursor, stepping backwards
    /// is as easy as stepping forwards.
    fn locations(&self) -> Vec<Loc> {
        let mut locs = vec![Loc::Input; self.tokens.len()];
        let (mut stack, mut out) = (0usize, 0usize);
        for ev in &self.events[..self.cursor] {
            match ev.kind {
                Kind::Output => {
                    locs[ev.target] = Loc::Output(out);
                    out += 1;
                }
                Kind::Push => {
                    locs[ev.target] = Loc::Stack(stack);
                    stack += 1;
                }
                Kind::Pop => {
                    locs[ev.target] = Loc::Output(out);
                    out += 1;
                    stack -= 1;
                }
                Kind::Match => {
                    locs[ev.target] = Loc::Gone;
                    if let Some(i) = ev.index {
                        locs[i] = Loc::Gone;
                    }
                    stack -= 1;
                }
                Kind::Done => {}
            }
        }
        locs
    }

    fn done(&self) -> bool {
        self.cursor == self.events.len()
    }

    fn step_forward(&mut self) -> bool {
        if self.cursor < self.events.len() {
            self.cursor += 1;
            true
        } else {
            false
        }
    }

    fn step_back(&mut self) {
        self.cursor = self.cursor.saturating_sub(1);
    }

    // ---- input -----------------------------------------------------------

    pub fn handle_input(&mut self) {
        if self.editing {
            while let Some(c) = get_char_pressed() {
                if c == '\u{8}' || c == '\u{7f}' {
                    self.field.pop();
                } else if is_typable(c) {
                    self.field.push(c);
                }
            }
            if is_key_pressed(KeyCode::Escape) {
                self.editing = false;
                self.error = None;
            }
            if is_key_pressed(KeyCode::Enter) {
                let expr = self.field.clone();
                match App::new(&expr) {
                    Ok(mut fresh) => {
                        fresh.interval = self.interval;
                        *self = fresh;
                    }
                    Err(e) => self.error = Some(e.to_string()),
                }
            }
            return;
        }

        while get_char_pressed().is_some() {}

        if is_key_pressed(KeyCode::Space)
            || is_key_pressed(KeyCode::Right)
            || is_key_pressed(KeyCode::Enter)
        {
            self.auto = false;
            self.step_forward();
        }
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Backspace) {
            self.auto = false;
            self.step_back();
        }
        if is_key_pressed(KeyCode::A) {
            self.toggle_auto();
        }
        if is_key_pressed(KeyCode::R) {
            self.cursor = 0;
            self.auto = false;
        }
        if is_key_pressed(KeyCode::Home) {
            self.cursor = 0;
        }
        if is_key_pressed(KeyCode::End) {
            self.cursor = self.events.len();
        }
        if is_key_pressed(KeyCode::Up) {
            self.interval = (self.interval * 0.8).max(0.15);
        }
        if is_key_pressed(KeyCode::Down) {
            self.interval = (self.interval * 1.25).min(3.0);
        }
        if is_key_pressed(KeyCode::E) {
            self.start_editing();
        }
    }

    fn toggle_auto(&mut self) {
        self.auto = !self.auto;
        self.timer = 0.0;
        if self.auto && self.done() {
            self.cursor = 0;
        }
    }

    fn start_editing(&mut self) {
        self.editing = true;
        self.auto = false;
        self.field = self.expr.clone();
        self.error = None;
        while get_char_pressed().is_some() {} // swallow the 'e' that opened us
    }

    // ---- animation -------------------------------------------------------

    pub fn update(&mut self, dt: f32) {
        if self.auto && !self.editing {
            self.timer += dt;
            if self.timer >= self.interval {
                self.timer = 0.0;
                if !self.step_forward() {
                    self.auto = false;
                }
            }
        }

        let f = 1.0 - (-12.0 * dt).exp();
        let locs = self.locations();
        for i in 0..self.tokens.len() {
            let (target, target_alpha) = match locs[i] {
                Loc::Input => (self.input_pos(i), 1.0),
                Loc::Stack(k) => (self.stack_pos(k), 1.0),
                Loc::Output(k) => (self.out_pos(k), 1.0),
                Loc::Gone => (self.pos[i], 0.0),
            };
            let cur = self.pos[i];
            self.pos[i] = cur + (target - cur) * f;
            let cur_a = self.alpha[i];
            self.alpha[i] = cur_a + (target_alpha - cur_a) * f;
        }

        let reading = self
            .cursor
            .checked_sub(1)
            .and_then(|c| self.events[c].index);
        match reading {
            Some(i) => {
                let target = self.input_pos(i) + vec2(0.0, 36.0);
                self.pointer += (target - self.pointer) * f;
                self.pointer_alpha += (1.0 - self.pointer_alpha) * f;
            }
            None => self.pointer_alpha += (0.0 - self.pointer_alpha) * f,
        }
    }

    // ---- drawing ---------------------------------------------------------

    fn draw_token(&self, i: usize, highlight: bool) {
        let a = self.alpha[i].clamp(0.0, 1.0);
        if a < 0.01 {
            return;
        }
        let c = token_color(&self.tokens[i]);
        let p = self.pos[i];
        let (x, y) = (p.x - self.tw / 2.0, p.y - TOK_H / 2.0);
        draw_rectangle(x, y, self.tw, TOK_H, Color { a: 0.25 * a, ..c });
        let edge = if highlight { GREEN } else { c };
        draw_rectangle_lines(x, y, self.tw, TOK_H, 2.0, Color { a, ..edge });
        let text = &self.tokens[i];
        let size = fit_size(text, self.tw - 8.0, 28.0);
        draw_text_centered(text, p.x, p.y, size, Color { a, ..WHITE });
    }

    pub fn draw(&mut self) {
        clear_background(Color::from_rgba(18, 18, 24, 255));
        let dim = Color::from_rgba(120, 120, 135, 255);
        let locs = self.locations();

        draw_text_centered("Shunting-yard algorithm", W / 2.0, 40.0, 40.0, WHITE);
        draw_text(
            &format!("step {}/{}", self.cursor, self.events.len()),
            W - 170.0,
            44.0,
            24.0,
            dim,
        );

        // input row: ghost outlines for tokens that have left
        draw_text("input", 20.0, INPUT_Y - 36.0, 22.0, dim);
        for (i, loc) in locs.iter().enumerate() {
            if *loc != Loc::Input {
                let p = self.input_pos(i);
                draw_rectangle_lines(
                    p.x - self.tw / 2.0,
                    p.y - TOK_H / 2.0,
                    self.tw,
                    TOK_H,
                    1.0,
                    Color::from_rgba(70, 70, 82, 255),
                );
            }
        }

        // output queue
        draw_text("output queue", OUT_X0, OUT_Y - 40.0, 22.0, dim);
        let base_y = OUT_Y + TOK_H / 2.0 + 6.0;
        draw_line(
            OUT_X0,
            base_y,
            OUT_X0 + self.tokens.len() as f32 * self.sp,
            base_y,
            1.5,
            Color::from_rgba(70, 70, 82, 255),
        );

        // operator stack container
        let (l, r, top) = (STACK_X - 48.0, STACK_X + 48.0, STACK_BASE - 6.0 * SLOT_H);
        let wall = Color::from_rgba(90, 90, 105, 255);
        draw_line(l, top, l, STACK_BASE, 2.0, wall);
        draw_line(l, STACK_BASE, r, STACK_BASE, 2.0, wall);
        draw_line(r, STACK_BASE, r, top, 2.0, wall);
        draw_text_centered("operator stack", STACK_X, STACK_BASE + 24.0, 22.0, dim);

        // tokens
        let done = self.done();
        for i in 0..self.tokens.len() {
            let highlight = done && matches!(locs[i], Loc::Output(_));
            self.draw_token(i, highlight);
        }

        // pointer under the token being read
        if self.pointer_alpha > 0.01 {
            let p = self.pointer;
            draw_triangle(
                vec2(p.x, p.y - 9.0),
                vec2(p.x - 9.0, p.y + 7.0),
                vec2(p.x + 9.0, p.y + 7.0),
                Color::from_rgba(255, 220, 60, (self.pointer_alpha * 255.0) as u8),
            );
        }

        // message
        let (msg, color) = match self.cursor.checked_sub(1) {
            None => (
                "Press Space to begin: read tokens left to right".to_string(),
                WHITE,
            ),
            Some(c) => (
                self.events[c].text.clone(),
                if self.events[c].kind == Kind::Done { GREEN } else { WHITE },
            ),
        };
        let size = fit_size(&msg, W - 80.0, 30.0);
        draw_text_centered(&msg, W / 2.0, 215.0, size, color);

        // precedence cheat-sheet
        let (tx, ty) = (990.0, 540.0);
        draw_text("precedence", tx, ty, 24.0, dim);
        draw_text("^      3  (right)", tx, ty + 30.0, 22.0, WHITE);
        draw_text("* /    2  (left)", tx, ty + 56.0, 22.0, WHITE);
        draw_text("+ -    1  (left)", tx, ty + 82.0, 22.0, WHITE);

        // controls
        let (bx, by) = (380.0, 650.0);
        let back = button(bx, by, 100.0, 38.0, "< Back", false);
        let step = button(bx + 110.0, by, 100.0, 38.0, "Step >", false);
        let auto = button(
            bx + 220.0,
            by,
            100.0,
            38.0,
            if self.auto { "Pause" } else { "Auto" },
            self.auto,
        );
        let reset = button(bx + 330.0, by, 100.0, 38.0, "Reset", false);
        let edit = button(bx + 440.0, by, 100.0, 38.0, "Edit", false);
        draw_text(
            &format!("speed: {:.2}s/step  (Up/Down)", self.interval),
            bx + 556.0,
            by + 26.0,
            20.0,
            dim,
        );
        draw_text(
            "Space/Right: step   Left: back   A: auto   R: reset   E: edit expression",
            20.0,
            H - 8.0,
            20.0,
            dim,
        );

        if !self.editing {
            if back {
                self.auto = false;
                self.step_back();
            }
            if step {
                self.auto = false;
                self.step_forward();
            }
            if auto {
                self.toggle_auto();
            }
            if reset {
                self.cursor = 0;
                self.auto = false;
            }
            if edit {
                self.start_editing();
            }
        }

        if self.editing {
            self.draw_editor();
        }
    }

    fn draw_editor(&self) {
        draw_rectangle(0.0, 0.0, W, H, Color::new(0.0, 0.0, 0.0, 0.65));
        let (bw, bh) = (900.0, 160.0);
        let (bx, by) = ((W - bw) / 2.0, (H - bh) / 2.0);
        draw_rectangle(bx, by, bw, bh, Color::from_rgba(30, 30, 44, 255));
        draw_rectangle_lines(bx, by, bw, bh, 2.0, SKYBLUE);
        draw_text(
            "Type an expression   (Enter: load, Esc: cancel)",
            bx + 24.0,
            by + 38.0,
            24.0,
            LIGHTGRAY,
        );
        let caret = if (get_time() * 2.0) as i64 % 2 == 0 { "_" } else { " " };
        draw_text(&format!("{}{}", self.field, caret), bx + 24.0, by + 92.0, 36.0, WHITE);
        if let Some(e) = &self.error {
            draw_text(e, bx + 24.0, by + 138.0, 24.0, RED);
        }
    }
}
