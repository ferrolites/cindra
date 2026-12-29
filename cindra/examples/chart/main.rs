//! A line chart drawn on the CPU in a `<canvas>`.
//!
//!   cargo run -p cindra --example chart

use cindra::canvas::{Anchor, Path};
use cindra::prelude::*;

const LINE: Color = Color::hex(0x3b82f6);
const GRID: Color = Color::hex(0x27272a);
const LABEL: Color = Color::hex(0xa1a1aa);

/// Room for the numbers beside the chart, and around the rest of it.
const LEFT: f32 = 40.0;
const EDGE: f32 = 12.0;

#[derive(UiState)]
struct App {
    /// Each is from 0 to 100.
    values: Vec<u32>,
    filled: bool,
}

#[ui_actions]
impl App {
    fn add(&mut self) {
        // Enough of a random walk for an example.
        let last = self.values.last().copied().unwrap_or(50);
        let step = (last * 37 + self.values.len() as u32 * 61) % 41;
        self.values.push((last + step).saturating_sub(20).min(100));
    }

    fn clear(&mut self) {
        self.values.clear();
    }
}

impl App {
    fn draw(&self, canvas: &mut Canvas) {
        let right = canvas.width() - EDGE;
        let bottom = canvas.height() - EDGE;
        let y_of = |value: f32| bottom - (bottom - EDGE) * value / 100.0;

        for mark in [0, 25, 50, 75, 100] {
            let y = y_of(mark as f32);
            canvas.line((LEFT, y), (right, y), 1.0, GRID);
            canvas.text_at(
                Anchor::End,
                &mark.to_string(),
                LEFT - 8.0,
                y - 8.0,
                12.0,
                LABEL,
            );
        }

        let step = (right - LEFT) / self.values.len().saturating_sub(1).max(1) as f32;
        let points: Vec<(f32, f32)> = self
            .values
            .iter()
            .enumerate()
            .map(|(i, &value)| (LEFT + step * i as f32, y_of(value as f32)))
            .collect();

        if self.filled && points.len() > 1 {
            let mut area = Path::new();
            area.move_to(LEFT, bottom);
            for &(x, y) in &points {
                area.line_to(x, y);
            }
            area.line_to(right, bottom).close();
            canvas.fill(&area, LINE.alpha(0.2));
        }
        canvas.lines(&points, 2.0, LINE);
        for (x, y) in points {
            canvas.fill_circle(x, y, 3.5, LINE);
        }
    }
}

fn main() -> cindra::Result {
    let app = App {
        values: vec![20, 45, 38, 62, 55, 80, 71],
        filled: true,
    };
    cindra::window("Cindra: chart")
        .size(640, 420)
        .canvas("chart", App::draw)
        .run(app, ui!("examples/chart/chart.html"))
}
