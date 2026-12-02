//! How the runtime copes with big lists, with no window.
//!
//!   cargo run --release -p cindra-runtime --example stress
//!   cargo run --release -p cindra-runtime --example stress -- scroll 50000
//!   cargo run --release -p cindra-runtime --example stress -- list 10000
//!
//! Builds the roster app with N people (4 nodes per row, plus one while selected),
//! then times the things an app does: mounting, resizing, adding, removing,
//! selecting and reversing. Every step also paints, as the window would, into a
//! 1920x1080 surface. Times are wall-clock milliseconds on this machine.
//!
//! `list` mounts every row, which is what a list outside a scroll container does.
//! `scroll` puts the rows in a 600 pixel scroll container, so only the ones near
//! the viewport exist; it also times scrolling. With no arguments it runs both.

use std::time::Instant;

use cindra_runtime::testing::Headless;
use cindra_runtime::testing::roster::{self, ADD, REMOVE, Roster};
use cindra_runtime::view::{Input, Update};

#[path = "common/probe.rs"]
mod probe;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let scrolling = match args.first().map(String::as_str) {
        Some("list") => vec![false],
        Some("scroll") => vec![true],
        _ => vec![false, true],
    };
    let sizes: Vec<u64> = match args.last().and_then(|n| n.parse().ok()) {
        Some(n) => vec![n],
        None => vec![1_000, 10_000, 50_000],
    };
    for scroll in scrolling {
        for &rows in &sizes {
            run(rows, scroll);
        }
    }
}

fn memory() -> String {
    probe::sample().map_or("n/a".into(), |s| s.describe())
}

fn report(label: &str, started: Instant, update: Option<&Update>) {
    let ms = started.elapsed().as_secs_f64() * 1000.0;
    match update {
        Some(update) => println!(
            "  {label:<28} {ms:>9.2} ms   bindings={:<7} layouts={} errors={}",
            update.work.bindings_run,
            update.work.layouts,
            update.errors.len()
        ),
        None => println!("  {label:<28} {ms:>9.2} ms"),
    }
}

fn run(rows: u64, scroll: bool) {
    let mode = if scroll {
        "in a scroll container"
    } else {
        "all mounted"
    };
    println!("\n{rows} rows, {mode}");
    println!("  memory at start: {}", memory());

    let started = Instant::now();
    let module = if scroll {
        roster::scrolling_module(600.0)
    } else {
        roster::module()
    };
    let mut ui = Headless::new(module, Roster::with_people(rows)).expect("mounts");
    report("mount + first layout + paint", started, None);

    let started = Instant::now();
    let update = ui.resize(1920, 1080).clone();
    report("resize to 1080p", started, Some(&update));
    println!("  memory with the list: {}", memory());
    println!("  rows mounted: {}", ui.nodes(roster::ROW).len());

    let started = Instant::now();
    let update = ui.change(|app| app.add()).clone();
    report("add one row (at the end)", started, Some(&update));

    let middle = rows / 2;
    let started = Instant::now();
    let update = ui.change(|app| app.remove(middle)).clone();
    report("remove one row (middle)", started, Some(&update));

    let started = Instant::now();
    let update = ui.change(|app| app.select(rows / 3)).clone();
    report("select a row", started, Some(&update));

    let started = Instant::now();
    let update = ui.change(|app| app.select(rows / 2 + 7)).clone();
    report("select another row", started, Some(&update));

    let started = Instant::now();
    let update = ui.handle(Input::PointerMoved { x: 200, y: 400 }).clone();
    report("move the pointer", started, Some(&update));

    if scroll {
        let started = Instant::now();
        let update = ui.handle(Input::Wheel { dy: 40 }).clone();
        report("scroll one notch", started, Some(&update));

        let started = Instant::now();
        let update = ui.handle(Input::Wheel { dy: 1_000_000 }).clone();
        report("jump to the end", started, Some(&update));

        let started = Instant::now();
        let update = ui.handle(Input::Wheel { dy: -500_000 }).clone();
        report("jump back up", started, Some(&update));
    }

    let started = Instant::now();
    let update = ui.click(ADD).clone();
    report("click Add (hit-test, event)", started, Some(&update));

    let started = Instant::now();
    let update = ui.change(|app| app.reverse()).clone();
    report("reverse the list", started, Some(&update));

    println!("  memory after: {}", memory());

    let started = Instant::now();
    drop(ui);
    report("drop everything", started, None);
    let _ = REMOVE;
}
