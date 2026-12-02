//! Java parser mode: a code editor on the left, the parse tree being built on
//! the right, and the parser's rule stack underneath the editor.

use crate::java::{analyze, replay, Analysis, Ev, TokKind, Tree, SAMPLES};
use crate::ui::*;
use macroquad::prelude::*;

// Layout
const ED_X: f32 = 10.0;
const ED_Y: f32 = 58.0;
const ED_W: f32 = 545.0;
const ED_H: f32 = 300.0;
const FONT: f32 = 18.0;
const LINE_H: f32 = 22.0;
const GUTTER: f32 = 38.0;
const PANE_X: f32 = 570.0;
const PANE_Y: f32 = 58.0;
const PANE_W: f32 = 700.0;
const PANE_H: f32 = 590.0;
const BAR_Y: f32 = 660.0;
const NODE_H: f32 = 28.0;
const NODE_FONT: f32 = 18.0;
const LEVEL_H: f32 = 64.0;

const BG: Color = Color::new(0.07, 0.07, 0.095, 1.0);

fn tok_color(kind: TokKind) -> Color {
    match kind {
        TokKind::Keyword => Color::from_rgba(199, 146, 234, 255),
        TokKind::Ident => Color::from_rgba(130, 177, 255, 255),
        TokKind::Int | TokKind::Float => Color::from_rgba(247, 140, 108, 255),
        TokKind::Str | TokKind::Char => Color::from_rgba(195, 232, 141, 255),
        TokKind::Op => Color::from_rgba(255, 203, 107, 255),
        TokKind::Eof => WHITE,
    }
}

fn leaf_label(text: &str) -> String {
    if text.chars().count() > 14 {
        let s: String = text.chars().take(12).collect();
        format!("{s}..")
    } else {
        text.to_string()
    }
}

#[derive(Clone)]
struct NodeInfo {
    label: String,
    color: Color,
    w: f32,
}

impl NodeInfo {
    fn new() -> Self {
        NodeInfo { label: String::new(), color: WHITE, w: 40.0 }
    }
}

#[derive(Clone, Copy, Default)]
struct NodeAnim {
    pos: Vec2,
    alpha: f32,
    seen: bool,
}

pub struct JavaView {
    // editor
    lines: Vec<Vec<char>>,
    row: usize,
    col: usize,
    scroll: usize,
    focused: bool,
    dirty: bool,
    cw: f32,
    repeat: KeyRepeat,

    // parse state
    analysis: Analysis,
    cursor: usize, // number of parser events applied
    tree: Tree,
    info: Vec<NodeInfo>,
    layout: Vec<Option<Vec2>>,
    anim: Vec<NodeAnim>,

    // camera
    cam: Vec2,
    zoom: f32,
    follow: bool,
    want_fit: bool,
    dragging: bool,
    prev_mouse: Vec2,

    // playback
    auto: bool,
    timer: f32,
    interval: f32,
    sample: usize,
}

impl JavaView {
    pub fn new() -> Self {
        let mut v = JavaView {
            lines: vec![Vec::new()],
            row: 0,
            col: 0,
            scroll: 0,
            focused: false,
            dirty: false,
            cw: measure_text("M", None, FONT as u16, 1.0).width.max(6.0),
            repeat: KeyRepeat::new(),
            analysis: analyze(""),
            cursor: 0,
            tree: replay(&[], 0, 0),
            info: Vec::new(),
            layout: Vec::new(),
            anim: Vec::new(),
            cam: Vec2::ZERO,
            zoom: 0.9,
            follow: true,
            want_fit: false,
            dragging: false,
            prev_mouse: Vec2::ZERO,
            auto: false,
            timer: 0.0,
            interval: 0.35,
            sample: 0,
        };
        v.load_text(SAMPLES[0]);
        v
    }

    // ---- loading and (re)parsing -------------------------------------------

    /// Replace the editor contents (used for files and stdin) and play the parse.
    pub fn set_source(&mut self, text: &str) {
        self.load_text(text);
    }

    fn load_text(&mut self, text: &str) {
        self.lines = text.lines().map(|l| l.chars().collect()).collect();
        if self.lines.is_empty() {
            self.lines.push(Vec::new());
        }
        self.row = 0;
        self.col = 0;
        self.scroll = 0;
        self.reanalyze(true);
    }

    /// Re-lex and re-parse the editor contents. `play` starts the parse from
    /// the beginning and auto-plays it; otherwise the finished tree is shown.
    fn reanalyze(&mut self, play: bool) {
        let src = self
            .lines
            .iter()
            .map(|l| l.iter().collect::<String>())
            .collect::<Vec<_>>()
            .join("\n");
        self.analysis = analyze(&src);
        let n = self.analysis.node_count;
        self.info = vec![NodeInfo::new(); n];
        self.anim = vec![NodeAnim::default(); n];
        if play {
            self.cursor = 0;
            self.auto = true;
            self.timer = 0.0;
            self.follow = true;
            self.zoom = 0.9;
            self.cam = Vec2::ZERO;
            self.want_fit = false;
        } else {
            self.cursor = self.analysis.events.len();
            self.auto = false;
            self.want_fit = true;
        }
        self.refresh();
    }

    /// Recompute the tree and its layout for the current cursor.
    fn refresh(&mut self) {
        self.tree = replay(&self.analysis.events, self.cursor, self.analysis.node_count);
        for id in 0..self.info.len() {
            if let Some(node) = &self.tree.nodes[id] {
                let (label, color) = match node.token {
                    Some(t) => {
                        let tok = &self.analysis.tokens[t];
                        (leaf_label(&tok.text), tok_color(tok.kind))
                    }
                    None => (node.rule.to_string(), Color::from_rgba(80, 200, 190, 255)),
                };
                if self.info[id].label != label {
                    self.info[id].w = (measure_text(&label, None, NODE_FONT as u16, 1.0).width + 18.0).max(40.0);
                    self.info[id].label = label;
                }
                self.info[id].color = color;
            }
        }
        self.layout = compute_layout(&self.tree, &self.info);
        if self.want_fit {
            self.fit();
            self.want_fit = false;
        }
    }

    fn fit(&mut self) {
        let mut min = vec2(f32::MAX, f32::MAX);
        let mut max = vec2(f32::MIN, f32::MIN);
        let mut any = false;
        for (id, p) in self.layout.iter().enumerate() {
            if let Some(p) = p {
                any = true;
                let hw = self.info[id].w / 2.0;
                min.x = min.x.min(p.x - hw);
                max.x = max.x.max(p.x + hw);
                min.y = min.y.min(p.y - NODE_H / 2.0);
                max.y = max.y.max(p.y + NODE_H / 2.0);
            }
        }
        self.follow = false;
        if !any {
            self.cam = Vec2::ZERO;
            self.zoom = 0.9;
            return;
        }
        let size = max - min;
        self.zoom = ((PANE_W - 40.0) / size.x).min((PANE_H - 40.0) / size.y).clamp(0.05, 1.2);
        self.cam = (min + max) / 2.0;
    }

    // ---- stepping ------------------------------------------------------------

    fn step_forward(&mut self) -> bool {
        if self.cursor >= self.analysis.events.len() {
            return false;
        }
        self.cursor += 1;
        self.refresh();
        true
    }

    fn step_back(&mut self) {
        if self.cursor > 0 {
            self.cursor -= 1;
            self.refresh();
        }
    }

    /// Advance until the next token is consumed.
    fn step_token(&mut self) {
        let n = self.analysis.events.len();
        if self.cursor >= n {
            return;
        }
        loop {
            self.cursor += 1;
            if self.cursor >= n || matches!(self.analysis.events[self.cursor - 1].ev, Ev::Leaf { .. }) {
                break;
            }
        }
        self.refresh();
    }

    fn reset(&mut self) {
        self.cursor = 0;
        self.auto = false;
        self.follow = true;
        self.zoom = 0.9;
        self.cam = Vec2::ZERO;
        self.refresh();
    }

    fn toggle_auto(&mut self) {
        self.auto = !self.auto;
        self.timer = 0.0;
        if self.auto && self.cursor >= self.analysis.events.len() {
            self.reset();
            self.auto = true;
        }
    }

    // ---- editor operations ---------------------------------------------------

    fn visible_rows(&self) -> usize {
        ((ED_H - 8.0) / LINE_H) as usize
    }

    fn ensure_visible(&mut self) {
        let rows = self.visible_rows();
        if self.row < self.scroll {
            self.scroll = self.row;
        } else if self.row >= self.scroll + rows {
            self.scroll = self.row + 1 - rows;
        }
    }

    fn insert_char(&mut self, c: char) {
        self.lines[self.row].insert(self.col, c);
        self.col += 1;
    }

    fn newline(&mut self, auto_indent: bool) {
        let rest = self.lines[self.row].split_off(self.col);
        let head = &self.lines[self.row];
        let mut indent = if auto_indent { head.iter().take_while(|c| **c == ' ').count() } else { 0 };
        if auto_indent && head.iter().rev().find(|c| **c != ' ') == Some(&'{') {
            indent += 4;
        }
        let mut new_line = vec![' '; indent];
        new_line.extend(rest);
        self.row += 1;
        self.col = indent;
        self.lines.insert(self.row, new_line);
    }

    fn insert_text(&mut self, text: &str) {
        for ch in text.chars() {
            match ch {
                '\n' => self.newline(false),
                '\t' => {
                    for _ in 0..4 {
                        self.insert_char(' ');
                    }
                }
                c if is_typable(c) => self.insert_char(c),
                _ => {}
            }
        }
    }

    fn backspace(&mut self) {
        if self.col > 0 {
            self.lines[self.row].remove(self.col - 1);
            self.col -= 1;
        } else if self.row > 0 {
            let cur = self.lines.remove(self.row);
            self.row -= 1;
            self.col = self.lines[self.row].len();
            self.lines[self.row].extend(cur);
        }
    }

    fn delete(&mut self) {
        if self.col < self.lines[self.row].len() {
            self.lines[self.row].remove(self.col);
        } else if self.row + 1 < self.lines.len() {
            let next = self.lines.remove(self.row + 1);
            self.lines[self.row].extend(next);
        }
    }

    fn place_caret(&mut self, m: Vec2) {
        let r = ((m.y - ED_Y - 4.0) / LINE_H).floor().max(0.0) as usize + self.scroll;
        self.row = r.min(self.lines.len() - 1);
        let c = ((m.x - (ED_X + GUTTER)) / self.cw).round().max(0.0) as usize;
        self.col = c.min(self.lines[self.row].len());
    }

    fn edit_keys(&mut self, dt: f32) {
        let ctrl = is_key_down(KeyCode::LeftControl)
            || is_key_down(KeyCode::RightControl)
            || is_key_down(KeyCode::LeftSuper)
            || is_key_down(KeyCode::RightSuper);
        let mut changed = false;

        while let Some(c) = get_char_pressed() {
            if is_typable(c) && !ctrl {
                self.insert_char(c);
                changed = true;
            }
        }
        if ctrl && is_key_pressed(KeyCode::V) {
            if let Some(text) = macroquad::miniquad::window::clipboard_get() {
                self.insert_text(&text);
                changed = true;
            }
        }
        if is_key_pressed(KeyCode::Tab) {
            self.insert_text("\t");
            changed = true;
        }
        if self.repeat.fire(KeyCode::Enter, dt) {
            self.newline(true);
            changed = true;
        }
        if self.repeat.fire(KeyCode::Backspace, dt) {
            self.backspace();
            changed = true;
        }
        if self.repeat.fire(KeyCode::Delete, dt) {
            self.delete();
            changed = true;
        }

        if self.repeat.fire(KeyCode::Left, dt) {
            if self.col > 0 {
                self.col -= 1;
            } else if self.row > 0 {
                self.row -= 1;
                self.col = self.lines[self.row].len();
            }
        }
        if self.repeat.fire(KeyCode::Right, dt) {
            if self.col < self.lines[self.row].len() {
                self.col += 1;
            } else if self.row + 1 < self.lines.len() {
                self.row += 1;
                self.col = 0;
            }
        }
        if self.repeat.fire(KeyCode::Up, dt) && self.row > 0 {
            self.row -= 1;
            self.col = self.col.min(self.lines[self.row].len());
        }
        if self.repeat.fire(KeyCode::Down, dt) && self.row + 1 < self.lines.len() {
            self.row += 1;
            self.col = self.col.min(self.lines[self.row].len());
        }
        if is_key_pressed(KeyCode::Home) {
            self.col = 0;
        }
        if is_key_pressed(KeyCode::End) {
            self.col = self.lines[self.row].len();
        }
        if is_key_pressed(KeyCode::Escape) {
            self.focused = false;
        }

        if changed {
            self.dirty = true;
        }
        self.ensure_visible();
    }

    // ---- input ---------------------------------------------------------------

    pub fn handle_input(&mut self, dt: f32) {
        let m = mouse_pos();
        let in_editor = rect_contains(ED_X, ED_Y, ED_W, ED_H, m);
        let in_pane = rect_contains(PANE_X, PANE_Y, PANE_W, PANE_H, m);

        if is_mouse_button_pressed(MouseButton::Left) {
            if in_editor {
                self.focused = true;
                self.place_caret(m);
            } else {
                self.focused = false;
                if in_pane {
                    self.dragging = true;
                }
            }
        }
        if self.dragging {
            if is_mouse_button_down(MouseButton::Left) {
                let d = m - self.prev_mouse;
                if d != Vec2::ZERO {
                    self.cam -= d / self.zoom;
                    self.follow = false;
                }
            } else {
                self.dragging = false;
            }
        }
        self.prev_mouse = m;

        let (_, wy) = mouse_wheel();
        if wy != 0.0 {
            if in_pane {
                let f = if wy > 0.0 { 1.1 } else { 1.0 / 1.1 };
                self.zoom = (self.zoom * f).clamp(0.05, 3.0);
            } else if in_editor {
                if wy > 0.0 {
                    self.scroll = self.scroll.saturating_sub(1);
                } else {
                    self.scroll = (self.scroll + 1).min(self.lines.len().saturating_sub(1));
                }
            }
        }

        // Stepping keys that work even while typing.
        if is_key_pressed(KeyCode::PageDown) {
            self.auto = false;
            self.step_forward();
        }
        if is_key_pressed(KeyCode::PageUp) {
            self.auto = false;
            self.step_back();
        }

        if self.focused {
            self.edit_keys(dt);
            return;
        }

        while get_char_pressed().is_some() {}
        if is_key_pressed(KeyCode::Space) || is_key_pressed(KeyCode::Right) {
            self.auto = false;
            self.step_forward();
        }
        if is_key_pressed(KeyCode::Left) || is_key_pressed(KeyCode::Backspace) {
            self.auto = false;
            self.step_back();
        }
        if is_key_pressed(KeyCode::T) {
            self.auto = false;
            self.step_token();
        }
        if is_key_pressed(KeyCode::A) {
            self.toggle_auto();
        }
        if is_key_pressed(KeyCode::R) || is_key_pressed(KeyCode::Home) {
            self.reset();
        }
        if is_key_pressed(KeyCode::End) {
            self.cursor = self.analysis.events.len();
            self.auto = false;
            self.refresh();
        }
        if is_key_pressed(KeyCode::F) {
            self.fit();
        }
        if is_key_pressed(KeyCode::Up) {
            self.interval = (self.interval * 0.8).max(0.03);
        }
        if is_key_pressed(KeyCode::Down) {
            self.interval = (self.interval * 1.25).min(2.0);
        }
    }

    // ---- animation -----------------------------------------------------------

    pub fn update(&mut self, dt: f32) {
        if self.dirty {
            self.dirty = false;
            self.reanalyze(false);
        }
        if self.auto {
            self.timer += dt;
            if self.timer >= self.interval {
                self.timer = 0.0;
                if !self.step_forward() {
                    self.auto = false;
                }
            }
        }

        let f = 1.0 - (-10.0 * dt).exp();
        for id in 0..self.anim.len() {
            match self.layout[id] {
                Some(target) => {
                    if !self.anim[id].seen {
                        // Grow out of the parent's position.
                        let start = self.tree.nodes[id]
                            .as_ref()
                            .and_then(|n| n.parent)
                            .filter(|&p| self.anim[p].seen)
                            .map(|p| self.anim[p].pos)
                            .unwrap_or(target);
                        self.anim[id] = NodeAnim { pos: start, alpha: 0.0, seen: true };
                    }
                    let a = self.anim[id];
                    self.anim[id].pos = a.pos + (target - a.pos) * f;
                    self.anim[id].alpha = a.alpha + (1.0 - a.alpha) * f;
                }
                None => {
                    let a = self.anim[id];
                    self.anim[id].alpha = a.alpha * (1.0 - f);
                    if self.anim[id].alpha < 0.02 {
                        self.anim[id].seen = false;
                        self.anim[id].alpha = 0.0;
                    }
                }
            }
        }

        if self.follow {
            if let Some(last) = self.tree.last {
                let target = self.anim[last].pos;
                self.cam += (target - self.cam) * f;
            }
        }
    }

    // ---- drawing -------------------------------------------------------------

    pub fn draw(&mut self) {
        clear_background(BG);
        self.draw_tree();

        // Opaque chrome drawn over the tree masks anything that spills out of its pane.
        draw_rectangle(0.0, 0.0, W, PANE_Y - 6.0, BG);
        draw_rectangle(0.0, 0.0, PANE_X - 8.0, H, BG);
        draw_rectangle(PANE_X + PANE_W + 4.0, 0.0, W, H, BG);
        draw_rectangle(0.0, PANE_Y + PANE_H + 4.0, W, H, BG);
        draw_rectangle_lines(PANE_X, PANE_Y, PANE_W, PANE_H, 1.5, Color::from_rgba(70, 70, 90, 255));

        let dim = Color::from_rgba(120, 120, 135, 255);
        draw_text("Java parser: recursive descent + Pratt expressions", 340.0, 34.0, 28.0, WHITE);
        draw_text("drag: pan   wheel: zoom", PANE_X + 8.0, PANE_Y + PANE_H - 8.0, 18.0, dim);
        draw_text(
            &format!("event {}/{}", self.cursor, self.analysis.events.len()),
            W - 170.0,
            34.0,
            24.0,
            dim,
        );

        self.draw_editor();
        self.draw_status();
        self.draw_stack();
        self.draw_controls();
    }

    fn to_screen(&self, p: Vec2) -> Vec2 {
        vec2(
            PANE_X + PANE_W / 2.0 + (p.x - self.cam.x) * self.zoom,
            PANE_Y + PANE_H / 2.0 + (p.y - self.cam.y) * self.zoom,
        )
    }

    fn draw_tree(&self) {
        // edges
        for (id, node) in self.tree.nodes.iter().enumerate() {
            let Some(node) = node else { continue };
            let Some(p) = node.parent else { continue };
            let (a, b) = (&self.anim[p], &self.anim[id]);
            let alpha = a.alpha.min(b.alpha);
            if alpha < 0.02 {
                continue;
            }
            let from = self.to_screen(a.pos + vec2(0.0, NODE_H / 2.0));
            let to = self.to_screen(b.pos - vec2(0.0, NODE_H / 2.0));
            draw_line(from.x, from.y, to.x, to.y, 1.5, Color::new(0.5, 0.55, 0.65, alpha));
        }

        // nodes
        for id in 0..self.anim.len() {
            let a = self.anim[id];
            if a.alpha < 0.02 {
                continue;
            }
            let info = &self.info[id];
            let c = self.to_screen(a.pos);
            let (w, h) = (info.w * self.zoom, NODE_H * self.zoom);
            if c.x + w / 2.0 < PANE_X
                || c.x - w / 2.0 > PANE_X + PANE_W
                || c.y + h / 2.0 < PANE_Y
                || c.y - h / 2.0 > PANE_Y + PANE_H
            {
                continue;
            }
            let open = self.tree.nodes[id].as_ref().map(|n| n.open).unwrap_or(false);
            draw_rectangle(c.x - w / 2.0, c.y - h / 2.0, w, h, Color { a: 0.28 * a.alpha, ..info.color });
            let (edge, thick) = if Some(id) == self.tree.last {
                (Color { a: a.alpha, ..YELLOW }, 3.0)
            } else if open {
                (Color::new(1.0, 1.0, 1.0, 0.9 * a.alpha), 2.0)
            } else {
                (Color { a: 0.8 * a.alpha, ..info.color }, 1.5)
            };
            draw_rectangle_lines(c.x - w / 2.0, c.y - h / 2.0, w, h, thick, edge);
            let size = NODE_FONT * self.zoom;
            if size >= 7.0 {
                draw_text_centered(&info.label, c.x, c.y, size, Color::new(1.0, 1.0, 1.0, a.alpha));
            }
        }
    }

    fn draw_editor(&self) {
        let border = if self.focused { SKYBLUE } else { Color::from_rgba(70, 70, 90, 255) };
        draw_rectangle(ED_X, ED_Y, ED_W, ED_H, Color::from_rgba(24, 24, 34, 255));
        draw_rectangle_lines(ED_X, ED_Y, ED_W, ED_H, 2.0, border);

        let dim = Color::from_rgba(100, 100, 115, 255);
        let rows = self.visible_rows();
        let end_row = (self.scroll + rows).min(self.lines.len());
        let x0 = ED_X + GUTTER;
        let max_cols = ((ED_W - GUTTER - 8.0) / self.cw) as usize;
        let row_top = |r: usize| ED_Y + 4.0 + (r - self.scroll) as f32 * LINE_H;
        let err = &self.analysis.error;

        for r in self.scroll..end_row {
            let is_err = err.as_ref().map(|e| e.line == r).unwrap_or(false);
            draw_text(
                &format!("{:>3}", r + 1),
                ED_X + 4.0,
                row_top(r) + LINE_H - 6.0,
                FONT,
                if is_err { RED } else { dim },
            );
        }

        if self.analysis.tokens.is_empty() {
            // lexing failed: show the raw text
            for r in self.scroll..end_row {
                let s: String = self.lines[r].iter().take(max_cols).collect();
                draw_text(&s, x0, row_top(r) + LINE_H - 6.0, FONT, LIGHTGRAY);
            }
        } else {
            for sp in &self.analysis.comments {
                if sp.line < self.scroll || sp.line >= end_row {
                    continue;
                }
                let line = &self.lines[sp.line];
                let end = sp.end.min(line.len()).min(max_cols);
                if sp.col >= end {
                    continue;
                }
                let s: String = line[sp.col..end].iter().collect();
                draw_text(
                    &s,
                    x0 + sp.col as f32 * self.cw,
                    row_top(sp.line) + LINE_H - 6.0,
                    FONT,
                    Color::from_rgba(100, 125, 105, 255),
                );
            }

            let consumed = self.tree.consumed;
            let lookahead = self.tree.next_token;
            for (idx, t) in self.analysis.tokens.iter().enumerate() {
                if t.kind == TokKind::Eof || t.line < self.scroll || t.line >= end_row || t.end > max_cols {
                    continue;
                }
                let x = x0 + t.col as f32 * self.cw;
                let w = (t.end - t.col) as f32 * self.cw;
                let top = row_top(t.line);
                if idx < consumed {
                    draw_rectangle(x - 1.0, top + 1.0, w + 2.0, LINE_H - 2.0, Color::from_rgba(40, 120, 70, 110));
                } else if idx == lookahead {
                    draw_rectangle(x - 1.0, top + 1.0, w + 2.0, LINE_H - 2.0, Color::from_rgba(255, 220, 60, 70));
                    draw_rectangle_lines(x - 1.0, top + 1.0, w + 2.0, LINE_H - 2.0, 1.5, YELLOW);
                }
                draw_text(&t.text, x, top + LINE_H - 6.0, FONT, tok_color(t.kind));
            }
        }

        if let Some(e) = err {
            if e.line >= self.scroll && e.line < end_row {
                let x = x0 + e.col as f32 * self.cw;
                let w = (e.len as f32 * self.cw).min(ED_X + ED_W - 6.0 - x).max(4.0);
                draw_rectangle(x, row_top(e.line) + LINE_H - 3.0, w, 2.0, RED);
            }
        }

        if self.focused && self.row >= self.scroll && self.row < end_row && (get_time() * 2.0) as i64 % 2 == 0 {
            let x = x0 + self.col as f32 * self.cw;
            let y = row_top(self.row);
            draw_line(x, y + 3.0, x, y + LINE_H - 3.0, 2.0, WHITE);
        }
        if !self.focused && self.lines.iter().all(|l| l.is_empty()) {
            draw_text("click here and type Java code", x0, ED_Y + 24.0, 20.0, dim);
        }
    }

    fn draw_status(&self) {
        let (x, y, w, h) = (10.0, 364.0, 545.0, 70.0);
        draw_rectangle(x, y, w, h, Color::from_rgba(24, 24, 34, 255));
        draw_rectangle_lines(x, y, w, h, 1.5, Color::from_rgba(70, 70, 90, 255));
        let (msg, color) = if self.cursor > 0 {
            let e = &self.analysis.events[self.cursor - 1];
            (e.text.clone(), if matches!(e.ev, Ev::Error) { RED } else { WHITE })
        } else if let (true, Some(e)) = (self.analysis.events.is_empty(), &self.analysis.error) {
            (format!("Lexer error: {}", e.msg), RED)
        } else {
            ("Press Step > to parse one event at a time, or Auto to watch it play.".to_string(), LIGHTGRAY)
        };
        for (i, l) in wrap_words(&msg, w - 16.0, 20.0).iter().take(3).enumerate() {
            draw_text(l, x + 8.0, y + 24.0 + i as f32 * 22.0, 20.0, color);
        }
    }

    fn draw_stack(&self) {
        let (x, y, w, h) = (10.0, 440.0, 545.0, 208.0);
        draw_rectangle(x, y, w, h, Color::from_rgba(24, 24, 34, 255));
        draw_rectangle_lines(x, y, w, h, 1.5, Color::from_rgba(70, 70, 90, 255));
        let dim = Color::from_rgba(120, 120, 135, 255);
        let la = match self.analysis.tokens.get(self.tree.next_token) {
            Some(t) if t.kind != TokKind::Eof => t.text.clone(),
            _ => "<end of file>".to_string(),
        };
        draw_text("Rule stack (innermost first)", x + 8.0, y + 22.0, 20.0, dim);
        draw_text(&format!("lookahead: {la}"), x + 300.0, y + 22.0, 20.0, YELLOW);
        let stack = &self.tree.stack;
        for (i, &id) in stack.iter().rev().take(7).enumerate() {
            let name = self.tree.nodes[id].as_ref().map(|n| n.rule).unwrap_or("?");
            let ry = y + 40.0 + i as f32 * 23.0;
            let color = if i == 0 { Color::from_rgba(80, 200, 190, 255) } else { LIGHTGRAY };
            draw_rectangle(x + 8.0, ry, w - 16.0, 21.0, Color::from_rgba(40, 44, 58, 255));
            draw_text(name, x + 14.0, ry + 16.0, 20.0, color);
        }
        if stack.len() > 7 {
            draw_text(&format!("(+{} more)", stack.len() - 7), x + w - 110.0, y + h - 6.0, 18.0, dim);
        }
        if stack.is_empty() {
            draw_text("(empty)", x + 14.0, y + 58.0, 20.0, dim);
        }
    }

    fn draw_controls(&mut self) {
        let dim = Color::from_rgba(120, 120, 135, 255);
        let y = BAR_Y;
        let mut x = 10.0;
        let mut next = |w: f32| {
            let cur = x;
            x += w + 8.0;
            (cur, w)
        };

        let (bx, bw) = next(82.0);
        let back = button(bx, y, bw, 34.0, "< Back", false);
        let (bx, bw) = next(82.0);
        let step = button(bx, y, bw, 34.0, "Step >", false);
        let (bx, bw) = next(100.0);
        let token = button(bx, y, bw, 34.0, "Token >>", false);
        let (bx, bw) = next(82.0);
        let auto = button(bx, y, bw, 34.0, if self.auto { "Pause" } else { "Auto" }, self.auto);
        let (bx, bw) = next(82.0);
        let reset = button(bx, y, bw, 34.0, "Reset", false);
        let (bx, bw) = next(82.0);
        let end = button(bx, y, bw, 34.0, "End", false);
        let (bx, bw) = next(82.0);
        let fit = button(bx, y, bw, 34.0, "Fit", false);
        let (bx, bw) = next(90.0);
        let follow = button(bx, y, bw, 34.0, "Follow", self.follow);
        let (bx, bw) = next(90.0);
        let sample = button(bx, y, bw, 34.0, "Sample", false);

        draw_text(
            &format!("speed {:.2}s/event (Up/Down)", self.interval),
            x + 10.0,
            y + 24.0,
            20.0,
            dim,
        );
        draw_text(
            "Click the code to edit. PageDown/PageUp: step anywhere.  Unfocused: Space/Left/Right step, T token, A auto, R reset, F fit.  Esc: leave editor.  F1: shunting-yard",
            10.0,
            H - 8.0,
            16.0,
            dim,
        );

        if back {
            self.auto = false;
            self.step_back();
        }
        if step {
            self.auto = false;
            self.step_forward();
        }
        if token {
            self.auto = false;
            self.step_token();
        }
        if auto {
            self.toggle_auto();
        }
        if reset {
            self.reset();
        }
        if end {
            self.cursor = self.analysis.events.len();
            self.auto = false;
            self.refresh();
        }
        if fit {
            self.fit();
        }
        if follow {
            self.follow = true;
        }
        if sample {
            self.sample = (self.sample + 1) % SAMPLES.len();
            self.load_text(SAMPLES[self.sample]);
        }
    }
}

// ---- tree layout ----------------------------------------------------------------

/// Simple "subtree width" layout: every node is centred over its children and
/// leaves are packed left to right.
fn compute_layout(tree: &Tree, info: &[NodeInfo]) -> Vec<Option<Vec2>> {
    let n = tree.nodes.len();
    let mut width = vec![0.0f32; n];
    let mut out = vec![None; n];
    if let Some(root) = tree.root {
        measure(root, tree, info, &mut width);
        place(root, 0.0, 0, tree, &width, &mut out);
    }
    out
}

fn measure(id: usize, tree: &Tree, info: &[NodeInfo], width: &mut [f32]) -> f32 {
    let mut kids = 0.0;
    if let Some(node) = &tree.nodes[id] {
        for &c in &node.children {
            kids += measure(c, tree, info, width);
        }
    }
    let w = (info[id].w + 12.0).max(kids);
    width[id] = w;
    w
}

fn place(id: usize, left: f32, depth: usize, tree: &Tree, width: &[f32], out: &mut [Option<Vec2>]) {
    let w = width[id];
    out[id] = Some(vec2(left + w / 2.0, depth as f32 * LEVEL_H));
    if let Some(node) = &tree.nodes[id] {
        let kids: f32 = node.children.iter().map(|&c| width[c]).sum();
        let mut x = left + (w - kids) / 2.0;
        for &c in &node.children {
            place(c, x, depth + 1, tree, width, out);
            x += width[c];
        }
    }
}
