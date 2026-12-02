//! Algorithm visualizer with two modes (macroquad):
//!
//!   F1  shunting-yard: infix to postfix, token by token
//!   F2  Java parser:   type or paste Java, watch the parse tree grow
//!
//! cargo run --release                         # starts in shunting-yard mode
//! cargo run --release -- "(1 + 2) * 3 ^ 2"    # ...with your own expression
//! cargo run --release -- --java Foo.java      # start in Java mode with a file
//! cat Foo.java | cargo run --release -- --java -   # ...or from stdin

mod algo;
mod java;
mod java_view;
mod shunting;
mod ui;

use macroquad::prelude::*;
use ui::{button, draw_text_centered, set_virtual_camera, H, W};

fn window_conf() -> Conf {
    Conf {
        window_title: "Parsing visualizer".to_owned(),
        window_width: W as i32,
        window_height: H as i32,
        window_resizable: true,
        ..Default::default()
    }
}

#[derive(PartialEq, Clone, Copy)]
enum Mode {
    Shunting,
    Java,
}

fn read_source(path: &str) -> Option<String> {
    use std::io::Read;
    if path == "-" {
        let mut s = String::new();
        std::io::stdin().read_to_string(&mut s).ok()?;
        Some(s)
    } else {
        match std::fs::read_to_string(path) {
            Ok(s) => Some(s),
            Err(e) => {
                eprintln!("Could not read {path}: {e}");
                None
            }
        }
    }
}

#[macroquad::main(window_conf)]
async fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut mode = Mode::Shunting;
    let mut java = java_view::JavaView::new();
    let mut expr_args: Vec<String> = Vec::new();

    let mut i = 0;
    while i < args.len() {
        if args[i] == "--java" {
            mode = Mode::Java;
            if let Some(path) = args.get(i + 1) {
                if let Some(src) = read_source(path) {
                    java.set_source(&src);
                }
                i += 1;
            }
        } else {
            expr_args.push(args[i].clone());
        }
        i += 1;
    }

    let arg = expr_args.join(" ");
    let mut shunting = if arg.trim().is_empty() {
        None
    } else {
        match shunting::App::new(&arg) {
            Ok(a) => Some(a),
            Err(e) => {
                eprintln!("Could not parse \"{arg}\": {e}. Using the default expression.");
                None
            }
        }
    }
    .unwrap_or_else(|| shunting::App::new(shunting::DEFAULT_EXPR).expect("default expression is valid"));

    loop {
        let dt = get_frame_time();
        if is_key_pressed(KeyCode::F1) {
            mode = Mode::Shunting;
        }
        if is_key_pressed(KeyCode::F2) {
            mode = Mode::Java;
        }

        set_virtual_camera();
        match mode {
            Mode::Shunting => {
                shunting.handle_input();
                shunting.update(dt);
                shunting.draw();
            }
            Mode::Java => {
                java.handle_input(dt);
                java.update(dt);
                java.draw();
            }
        }

        // Mode tabs, drawn last so they sit on top of both modes.
        if button(10.0, 8.0, 150.0, 30.0, "F1 Shunting-yard", mode == Mode::Shunting) {
            mode = Mode::Shunting;
        }
        if button(168.0, 8.0, 150.0, 30.0, "F2 Java parser", mode == Mode::Java) {
            mode = Mode::Java;
        }
        let _ = draw_text_centered;

        next_frame().await;
    }
}
