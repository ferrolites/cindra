//! A display with a scale factor.

use cindra_compiler::compile;
use cindra_runtime::state::UiState;
use cindra_runtime::testing::{Headless, counter};
use cindra_runtime::view::Input;

const BLUE: [u8; 3] = [0x25, 0x63, 0xeb];

#[test]
fn painting_is_scaled_and_layout_is_not() {
    let html = r#"<div><div id="box" class="w-32 h-32 bg-blue-600"></div></div>"#;
    let module = compile(html, &counter::Counter::table()).unwrap();
    let mut ui = Headless::new(module, counter::Counter::default()).unwrap();
    ui.set_scale(1.5);

    assert_eq!(ui.node("box").unwrap().abs_rect.width(), 128);
    assert_eq!(ui.surface().rgb(190, 190), BLUE);
    assert_ne!(ui.surface().rgb(194, 194), BLUE);

    // A partial repaint lands in the same place.
    ui.handle(Input::PointerMoved { x: 10, y: 10 });
    assert_eq!(ui.surface().rgb(190, 190), BLUE);
}
