//! Throwaway experiment: what does text cost in private memory?
//!
//! Prints the process's private working set after each step of getting text onto
//! a pixmap, with no window, so the numbers are the cost of the text stack alone.
//! Run release builds only.
//!
//!   cargo run --release -p cindra-runtime --example text_spike -- system
//!   cargo run --release -p cindra-runtime --example text_spike -- path <font dir>
//!
//! - `system`: Parley's default. System fonts are on; "Arial" is asked for by name.
//! - `path`: system fonts are off. Only the fonts in `<font dir>` exist.
//!
//! This is a measurement script, not part of Cindra. Delete it, or turn it into
//! a benchmark, once the numbers have been used.

use std::env;
use std::path::PathBuf;
use std::time::Instant;

use parley::fontique::{Collection, CollectionOptions, SourceCache};
use parley::{FontContext, FontFamily, Layout, LayoutContext, PositionedLayoutItem, StyleProperty};
use vello_cpu::peniko::Color;
use vello_cpu::{Glyph, Pixmap, RenderContext, Resources};

#[path = "common/probe.rs"]
mod probe;

/// Asked for in both variants, the way CSS would.
const FAMILIES: &str = "Arial, Helvetica, sans-serif";

const HELLO: &str = "Hello, Cindra";
const SENTENCE: &str = "The quick brown fox jumps over the lazy dog. ";
const CJK: &str = "日本語のテキストを表示します。中文文本测试。한국어 텍스트입니다。";

struct Steps {
    started: Instant,
}

impl Steps {
    fn report(&self, step: &str) {
        let memory = probe::sample().map_or_else(|| "n/a".into(), |m| m.describe());
        println!(
            "{step:<42} {memory}   t={:>7.1}ms",
            self.started.elapsed().as_secs_f64() * 1000.0
        );
    }
}

fn shape(
    layout_cx: &mut LayoutContext,
    font_cx: &mut FontContext,
    text: &str,
    width: f32,
) -> Layout<[u8; 4]> {
    let mut builder = layout_cx.ranged_builder(font_cx, text, 1.0, true);
    builder.push_default(StyleProperty::FontSize(16.0));
    builder.push_default(StyleProperty::FontFamily(FontFamily::from(FAMILIES)));
    let mut layout: Layout<[u8; 4]> = builder.build(text);
    layout.break_all_lines(Some(width));
    layout
}

fn draw(layout: &Layout<[u8; 4]>, ctx: &mut RenderContext, resources: &mut Resources, top: f64) {
    ctx.set_paint(Color::from_rgb8(255, 255, 255));
    for line in layout.lines() {
        for item in line.items() {
            let PositionedLayoutItem::GlyphRun(run) = item else {
                continue;
            };
            let glyphs = run.positioned_glyphs().map(|g| Glyph {
                id: g.id,
                x: g.x,
                y: g.y + top as f32,
            });
            ctx.glyph_run(resources, run.run().font())
                .font_size(run.run().font_size())
                .hint(true)
                .fill_glyphs(glyphs)
                .expect("glyphs draw");
        }
    }
}

fn font_context(args: &[String]) -> FontContext {
    match args.first().map(String::as_str) {
        Some("system") => FontContext::new(),
        Some("path") => {
            let dir = PathBuf::from(args.get(1).expect("path needs a font directory"));
            let mut collection = Collection::new(CollectionOptions {
                shared: false,
                system_fonts: false,
            });
            collection.load_fonts_from_paths([dir]);
            FontContext {
                collection,
                source_cache: SourceCache::default(),
            }
        }
        _ => panic!("usage: text_spike system | text_spike path <font dir>"),
    }
}

fn main() {
    let args: Vec<String> = env::args().skip(1).collect();
    let steps = Steps {
        started: Instant::now(),
    };
    println!("variant: {}", args.join(" "));
    steps.report("0  process start");

    let mut font_cx = font_context(&args);
    steps.report("1  font context created");
    let mut layout_cx = LayoutContext::new();
    steps.report("2  layout context created");

    let hello = shape(&mut layout_cx, &mut font_cx, HELLO, 700.0);
    steps.report("3  shaped \"Hello, Cindra\"");

    let latin = shape(&mut layout_cx, &mut font_cx, &SENTENCE.repeat(23), 700.0);
    steps.report("4  shaped ~1000 Latin characters");

    let cjk = shape(&mut layout_cx, &mut font_cx, &CJK.repeat(3), 700.0);
    steps.report("5  shaped CJK text");

    let mut ctx = RenderContext::new(800, 400);
    let mut pixmap = Pixmap::new(800, 400);
    let mut resources = Resources::new();
    steps.report("6  render context + 800x400 pixmap");

    draw(&hello, &mut ctx, &mut resources, 0.0);
    draw(&latin, &mut ctx, &mut resources, 30.0);
    draw(&cjk, &mut ctx, &mut resources, 330.0);
    ctx.flush();
    ctx.render(&mut pixmap, &mut resources);
    steps.report("7  drew all three");

    drop((hello, latin, cjk, ctx, pixmap, resources));
    steps.report("8  dropped layouts and render state");

    drop((font_cx, layout_cx));
    steps.report("9  dropped font and layout contexts");
}
