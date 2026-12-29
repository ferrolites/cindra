//! `<canvas>`: the app draws it from its state.

use cindra::canvas::{Anchor, Path};
use cindra::prelude::*;
use cindra::runtime::testing::Headless;
use cindra_compiler::compile;

const RED: Color = Color::rgb(255, 0, 0);

#[derive(UiState, Default)]
struct App {
    /// How much of the canvas is filled, in pixels.
    level: u32,
    other: u32,
    shown: bool,
}

#[ui_actions]
impl App {
    fn fill(&mut self) {
        self.level += 50;
    }

    fn unrelated(&mut self) {
        self.other += 1;
    }

    fn toggle(&mut self) {
        self.shown = !self.shown;
    }
}

impl App {
    fn draw(&self, canvas: &mut Canvas) {
        canvas.fill_rect(0.0, 0.0, self.level as f32, canvas.height(), RED);
    }
}

const MARKUP: &str = r#"
<main class="flex flex-col items-start bg-black">
  <canvas id="level" class="w-48 h-24 bg-blue-600"></canvas>
  <button id="fill" class="w-8 h-8" @click="fill()"></button>
  <button id="unrelated" class="w-8 h-8" @click="unrelated()"></button>
  <button id="toggle" class="w-8 h-8" @click="toggle()"></button>
  <canvas id="extra" class="w-8 h-8" x-show="shown"></canvas>
</main>
"#;

const BLUE: [u8; 3] = [0x25, 0x63, 0xeb];

fn screen(markup: &str) -> Headless<App> {
    let module = compile(markup, &<App as UiState>::table()).unwrap_or_else(|e| panic!("{e}"));
    Headless::new(module, App::default()).expect("mounts")
}

fn app() -> Headless<App> {
    let mut ui = screen(MARKUP);
    ui.canvas("level", App::draw);
    ui
}

/// One canvas filling most of the window, drawn by `draw`.
fn drawn(draw: impl Fn(&App, &mut Canvas) + 'static) -> Headless<App> {
    let mut ui =
        screen(r#"<main class="items-start"><canvas id="c" class="w-96 h-96"></canvas></main>"#);
    ui.canvas("c", draw);
    ui
}

#[test]
fn it_shows_the_state_and_follows_it() {
    let mut ui = app();
    assert_eq!(ui.surface().rgb(10, 10), BLUE, "empty shows the background");

    let update = ui.click("fill").clone();
    assert_eq!(update.work.canvases, 1);
    assert_eq!(update.work.layouts, 0, "drawing moves nothing");
    assert_eq!(ui.surface().rgb(10, 80), [255, 0, 0]);
    assert_eq!(ui.surface().rgb(60, 80), BLUE);
}

#[test]
fn only_a_drawing_that_changed_is_painted() {
    let mut ui = app();
    ui.hover("unrelated");
    let update = ui.click("unrelated").clone();
    assert_eq!(update.work.canvases, 1, "the app may have changed");
    let canvas = ui.node("level").expect("canvas").abs_rect;
    assert!(
        update
            .damage
            .is_none_or(|damage| !damage.intersects(&canvas)),
        "but it came out the same"
    );
    // Moving the pointer cannot change the app.
    assert_eq!(ui.hover("level").work.canvases, 0);
}

#[test]
fn a_hidden_canvas_is_drawn_once_it_shows() {
    let mut ui = app();
    let update = ui.canvas("extra", |_, canvas| {
        canvas.fill_rect(0.0, 0.0, canvas.width(), canvas.height(), RED);
    });
    assert_eq!(update.work.canvases, 1, "only the one that shows");
    ui.click("toggle");
    let rect = ui.node("extra").expect("extra").abs_rect;
    let (x, y) = (rect.x0 as u32 + 5, rect.y0 as u32 + 5);
    assert_eq!(ui.surface().rgb(x, y), [255, 0, 0]);
    ui.click("toggle");
    assert_eq!(ui.surface().rgb(x, y), [0, 0, 0]);
}

#[test]
fn it_is_told_its_size_and_cannot_draw_outside_it() {
    let mut ui = screen(
        r#"<main class="flex"><div class="w-8"></div><canvas id="c" class="grow h-8"></canvas></main>"#,
    );
    ui.canvas("c", |_, canvas| {
        let (width, height) = (canvas.width(), canvas.height());
        canvas.fill_rect(-100.0, -100.0, 5000.0, 5000.0, Color::WHITE);
        canvas.fill_rect(width - 10.0, height - 10.0, 10.0, 10.0, RED);
    });
    for width in [800, 500] {
        ui.resize(width, 300);
        assert_eq!(ui.surface().rgb(width - 5, 27), [255, 0, 0]);
        assert_eq!(ui.surface().rgb(100, 5), [255, 255, 255]);
        assert_eq!(ui.surface().rgb(31, 5), [0, 0, 0], "left of it");
        assert_eq!(ui.surface().rgb(100, 33), [0, 0, 0], "below it");
    }
}

#[test]
fn a_reload_keeps_what_draws_it() {
    let mut ui = app();
    ui.click("fill");
    let moved = MARKUP.replace("w-48 h-24", "w-96 h-48");
    let module = compile(&moved, &<App as UiState>::table()).expect("compiles");
    ui.reload(module).expect("reloads");
    assert_eq!(ui.surface().rgb(10, 170), [255, 0, 0]);
    assert_eq!(ui.surface().rgb(300, 170), BLUE);
}

#[test]
fn shapes_lines_text_and_see_through_colours() {
    let ui = drawn(|_, canvas| {
        canvas.fill_circle(50.0, 50.0, 20.0, RED);
        canvas.lines(&[(100.0, 50.0), (150.0, 50.0), (150.0, 100.0)], 4.0, RED);
        canvas.fill_rect(200.0, 0.0, 50.0, 50.0, Color::WHITE.alpha(0.5));
        let mut triangle = Path::new();
        triangle
            .move_to(0.0, 200.0)
            .line_to(100.0, 200.0)
            .line_to(0.0, 300.0)
            .close();
        canvas.fill(&triangle, RED);
        for (row, anchor) in [Anchor::Start, Anchor::Middle, Anchor::End]
            .into_iter()
            .enumerate()
        {
            let y = 200.0 + 40.0 * row as f32;
            canvas.text_at(anchor, "HHHH", 250.0, y, 20.0, Color::WHITE);
        }
    });
    let rgb = |x, y| ui.surface().rgb(x, y);
    assert_eq!(rgb(50, 50), [255, 0, 0]);
    assert_eq!(rgb(68, 68), [0, 0, 0], "a circle has no corners");
    assert_eq!(rgb(125, 50), [255, 0, 0]);
    assert_eq!(rgb(150, 80), [255, 0, 0]);
    let half = rgb(220, 20)[0];
    assert!((126..=130).contains(&half), "{half}");
    assert_eq!(rgb(20, 220), [255, 0, 0]);
    assert_eq!(rgb(90, 290), [0, 0, 0]);

    // Each anchor puts the text on its own side of x = 250.
    let lit = |row: u32, from: u32, to: u32| {
        let top = 200 + 40 * row;
        (from..to).any(|x| (top..top + 30).any(|y| rgb(x, y)[0] > 128))
    };
    assert!(!lit(0, 180, 249) && lit(0, 250, 330));
    assert!(lit(1, 180, 250) && lit(1, 250, 330));
    assert!(lit(2, 180, 250) && !lit(2, 252, 330));
}

#[test]
fn numbers_that_make_no_sense_do_not_break_painting() {
    let ui = drawn(|_, canvas| {
        for n in [f32::NAN, f32::INFINITY, f32::MAX, -1e30, 1e6, -1e6] {
            canvas.fill_rect(0.0, 0.0, n, n, Color::WHITE);
            canvas.lines(&[(0.0, 0.0), (n, 50.0), (9.0, n)], 2.0, Color::WHITE);
            canvas.fill_circle(n, n, n, Color::WHITE);
            canvas.text("x", n, n, n, Color::WHITE);
        }
        canvas.fill_rect(0.0, 0.0, 20.0, 20.0, RED);
    });
    assert_eq!(ui.surface().rgb(10, 10), [255, 0, 0]);
}

/// The painter skips shapes that are not in the strip it is painting, so one that
/// crosses many strips must come out whole.
#[test]
fn shapes_that_cross_strips_have_no_gaps() {
    for scale in [1.0, 1.25, 2.0] {
        let mut ui = drawn(|_, canvas| {
            canvas.line((20.0, 0.0), (20.0, 380.0), 6.0, RED);
            canvas.fill_circle(200.0, 190.0, 150.0, RED);
        });
        ui.set_scale(scale);
        let at = |x: f32, y: f32| ui.surface().rgb((x * scale) as u32, (y * scale) as u32);
        for y in 1..379 {
            assert_eq!(at(20.0, y as f32), [255, 0, 0], "line, row {y} at {scale}");
        }
        for y in 45..335 {
            assert_eq!(
                at(200.0, y as f32),
                [255, 0, 0],
                "circle, row {y} at {scale}"
            );
        }
    }
}

#[test]
fn it_is_sharp_on_a_scaled_display() {
    let mut ui = app();
    ui.click("fill");
    ui.set_scale(2.0);
    assert_eq!(ui.surface().rgb(99, 150), [255, 0, 0]);
    assert_eq!(ui.surface().rgb(101, 150), BLUE);
}
