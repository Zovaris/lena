//! The terminal's macOS app: one Rune window, empty for now.
//!
//! `cargo run` opens the window. With `--features tooling`,
//! `cargo run --features tooling -- --snap out.png --scene empty` renders it headless.

use rune::{AppSpec, Color, Cx, El, el};

/// Window background (Graphite).
const BG: u32 = 0x272c30;

/// Window size in points.
const SIZE: (f32, f32) = (960.0, 600.0);

#[derive(Default)]
struct State;

fn view(_: &State, _: &mut Cx<State>) -> El {
    el().key("root").w_full().h_full().fill(Color::srgb(BG))
}

fn main() {
    rune::run(AppSpec::<State> {
        scenes: &[("empty", |_| {})],
        ..AppSpec::new(env!("CARGO_PKG_NAME"), SIZE, State::default, view)
    });
}

#[cfg(test)]
mod tests {
    use super::*;
    use rune::{Env, Runtime};

    #[test]
    fn the_window_fills_its_size() {
        let env = Env {
            system_dark: true,
            scale: 2.0,
        };
        let mut rt = Runtime::new(State, view, SIZE, env);
        rt.frame(0.0);
        let (rect, _) = rt.presented("root").expect("root is presented");
        assert_eq!((rect[2], rect[3]), SIZE);
    }
}
