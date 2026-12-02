//! Paints the counter with no window and saves the picture as a PNG.
//!
//!   cargo run --release -p cindra-runtime --example snapshot -- counter.png
//!
//! The same machinery the tests use, for looking at the result by eye.

use std::error::Error;
use std::fs::File;
use std::io::BufWriter;

use cindra_runtime::testing::Headless;
use cindra_runtime::testing::counter::{self, ADD_BUTTON, Counter, OPEN_BUTTON};

fn main() -> Result<(), Box<dyn Error>> {
    let path = std::env::args().nth(1).unwrap_or("counter.png".into());

    let mut ui = Headless::new(counter::module(), Counter::default())?;
    ui.resize(480, 360);
    for _ in 0..3 {
        ui.click(ADD_BUTTON);
    }
    ui.click(OPEN_BUTTON);
    ui.hover(ADD_BUTTON);

    let surface = ui.surface();
    let (width, height) = {
        use cindra_runtime::render::Surface;
        surface.size()
    };
    let mut encoder = png::Encoder::new(BufWriter::new(File::create(&path)?), width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()?
        .write_image_data(&surface.to_rgba())?;
    println!("wrote {path} ({width}x{height})");
    Ok(())
}
