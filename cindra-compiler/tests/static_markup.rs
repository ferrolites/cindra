//! Markup in, module out, and the module on a headless screen.

use cindra_compiler::{CompileError, compile};
use cindra_ir::{
    ActionIdx, Content, Decl, FieldIdx, FieldTable, FlexDirection, IrModule, Length, NodeIdx,
    NodeKey, NodeKind, Side,
};
use cindra_runtime::state::{StateError, StateStep, UiState, Value};
use cindra_runtime::testing::{Headless, form};
use cindra_runtime::view::View;

struct NoState;

impl UiState for NoState {
    fn table() -> FieldTable {
        FieldTable {
            structs: Vec::new(),
            actions: Vec::new(),
        }
    }

    fn read(&self, _: FieldIdx, _: &[StateStep]) -> Result<Value<'_>, StateError> {
        Err(StateError::NoSuchField)
    }

    fn call(&mut self, _: ActionIdx, _: &[Value<'static>]) -> Result<(), StateError> {
        Err(StateError::NoSuchAction)
    }

    fn take_changed(&mut self) -> Vec<FieldIdx> {
        Vec::new()
    }
}

fn module(source: &str) -> IrModule {
    compile(source, &NoState::table()).expect("compiles")
}

fn error(source: &str) -> CompileError {
    compile(source, &NoState::table()).expect_err("does not compile")
}

fn screen(source: &str) -> Headless<NoState> {
    Headless::new(module(source), NoState).expect("mounts")
}

#[test]
fn a_tree_of_elements_becomes_nodes_parents_first() {
    let module = module(r#"<div id="a"><p id="b">Hi  there</p><div id="c"></div></div>"#);

    assert_eq!(module.nodes.len(), 3);
    assert_eq!(module.nodes[0].key, NodeKey::from_id("a"));
    assert_eq!(module.nodes[0].end, NodeIdx(3));
    assert_eq!(module.nodes[1].parent, Some(NodeIdx(0)));
    assert_eq!(module.nodes[2].end, NodeIdx(3));
    let Content::Element {
        text: Some(text), ..
    } = module.nodes[1].content
    else {
        panic!("the paragraph has text");
    };
    assert_eq!(module.strings[text.0 as usize], "Hi there");
}

#[test]
fn blocks_stack_and_flex_makes_a_row() {
    let ui = screen(
        r#"<div>
             <div id="block"><div id="a" class="h-4 w-4"></div><div id="b" class="h-4 w-4"></div></div>
             <div class="flex"><div id="c" class="h-4 w-4"></div><div id="d" class="h-4 w-4"></div></div>
           </div>"#,
    );
    let rect = |id| ui.node(id).expect("node").abs_rect;

    assert_eq!((rect("b").x0, rect("b").y0), (0, 16), "below a");
    assert_eq!((rect("d").x0, rect("d").y0), (16, 32), "beside c");
}

#[test]
fn utility_classes_size_and_paint_as_in_tailwind() {
    let ui = screen(
        r#"<div class="p-4 bg-black">
             <div id="box" class="w-32 h-8 bg-blue-600 hover:bg-blue-500"></div>
           </div>"#,
    );
    let area = ui.node("box").expect("box").abs_rect;
    assert_eq!(
        (area.x0, area.y0, area.width(), area.height()),
        (16, 16, 128, 32)
    );
    assert_eq!(ui.surface().rgb(20, 20), [0x25, 0x63, 0xeb]);
}

#[test]
fn hover_does_nothing_yet_on_an_element_with_no_event() {
    let mut ui =
        screen(r#"<div><div id="box" class="w-8 h-8 bg-blue-600 hover:bg-blue-500"></div></div>"#);
    // A gap, kept visible here: only an element that takes the pointer shows
    // hover, and with no directives yet only inputs do.
    ui.hover("box");
    assert_eq!(ui.surface().rgb(2, 2), [0x25, 0x63, 0xeb]);
}

#[test]
fn text_colour_and_size_are_inherited() {
    let module = module(r#"<div class="text-xl text-red-500"><span>a</span></div>"#);
    let span = &module.styles[module.nodes[1].style.0 as usize];
    assert!(span.base.contains(&Decl::FontSize(20.0)));
    assert!(span.base.iter().any(|d| matches!(d, Decl::TextColor(_))));
    // The box itself shows no text, so it needs neither.
    let outer = &module.styles[module.nodes[0].style.0 as usize];
    assert!(!outer.base.contains(&Decl::FontSize(20.0)));
}

#[test]
fn classes_apply_in_the_order_written() {
    let module = module(r#"<div class="p-2 pl-4"></div>"#);
    let decls = &module.styles[0].base;
    let left = decls.iter().rev().find_map(|d| match d {
        Decl::Padding(Side::Left, px) => Some(*px),
        _ => None,
    });
    assert_eq!(left, Some(16.0));
    assert!(!decls.contains(&Decl::FlexDirection(FlexDirection::Column)));
}

#[test]
fn inputs_and_scrolling_elements_get_their_kinds() {
    let module = module(r#"<div class="overflow-y-auto"><input type="text"></div>"#);
    let kind = |at: usize| match module.nodes[at].content {
        Content::Element { kind, .. } => kind,
        _ => panic!("an element"),
    };
    assert_eq!(kind(0), NodeKind::Scroll);
    assert_eq!(kind(1), NodeKind::TextInput);
}

#[test]
fn a_canvas_has_its_own_kind_and_a_default_size() {
    let module = module(
        r#"<div><canvas id="chart" class="w-96"></canvas><canvas gpu id="scene"></canvas></div>"#,
    );
    assert!(matches!(
        module.nodes[2].content,
        Content::Element {
            kind: NodeKind::GpuCanvas,
            text: None
        }
    ));
    let canvas = &module.nodes[1];
    assert_eq!(canvas.key, NodeKey::from_id("chart"));
    assert!(matches!(
        canvas.content,
        Content::Element {
            kind: NodeKind::Canvas,
            text: None
        }
    ));
    // The class comes after the default, so it wins.
    let decls = &module.styles[canvas.style.0 as usize].base;
    assert_eq!(
        decls[..],
        [
            Decl::Width(Length::Px(300.0)),
            Decl::Height(Length::Px(150.0)),
            Decl::Width(Length::Px(384.0)),
        ]
    );
}

#[test]
fn a_canvas_written_wrong_is_refused() {
    for (source, why) in [
        (r#"<canvas gpu="yes" id="c"></canvas>"#, "takes no value"),
        ("<canvas></canvas>", "needs an `id`"),
        (r#"<canvas gpu id=""></canvas>"#, "needs an `id`"),
        (r#"<canvas id="c">hi</canvas>"#, "must be empty"),
        (r#"<canvas gpu id="c"><p></p></canvas>"#, "must be empty"),
        (r#"<canvas gpu id="c" x-text="n"></canvas>"#, "`x-text`"),
        (r#"<canvas gpu id="c" x-model="n"></canvas>"#, "`x-model`"),
        (
            r#"<canvas gpu id="c" class="overflow-y-auto"></canvas>"#,
            "cannot scroll",
        ),
        ("<div gpu></div>", "unsupported attribute `gpu`"),
    ] {
        let found = error(source).to_string();
        assert!(found.contains(why), "{source}: {found}");
    }
}

#[test]
fn a_gpu_canvas_stays_empty_and_the_rest_of_the_screen_works() {
    let view = |source| View::new(module(source), NoState).expect("mounts");
    let with = view(r#"<div><canvas gpu id="c"></canvas><p id="text">hi</p></div>"#);
    assert!(with.has_gpu_canvas(), "so the window can say so");
    assert_eq!(with.text(NodeKey::from_id("text")), Some("hi"));
    assert!(!view(r#"<div><canvas id="c"></canvas></div>"#).has_gpu_canvas());
}

#[test]
fn the_example_file_compiles_and_mounts() {
    let ui = screen(include_str!("../examples/hello.html"));
    assert!(ui.node("search").is_some());
    assert!(ui.node("people").expect("list").scroll_max > 0);
}

#[test]
fn an_error_says_where_and_why() {
    let found = error("<div>\n  <p>ok</p>\n  <blink>no</blink>\n</div>");
    assert_eq!((found.line, found.column), (3, 3));
    assert_eq!(found.to_string(), "3:3: unsupported element <blink>");
}

#[test]
fn what_is_outside_the_subset_is_refused() {
    let cases = [
        (
            "<div class=\"border-t\"></div>",
            "unsupported class `border-t`",
        ),
        ("<div class=\"floaty\"></div>", "unsupported class `floaty`"),
        ("<div class=\"w-inf\"></div>", "unsupported class"),
        ("<div class=\"p-1e9\"></div>", "unsupported class"),
        ("<div x-text=\"name\"></div>", "the app has no field `name`"),
        ("<div @click=\"go()\"></div>", "the app has no action `go`"),
        ("<div style=\"color: red\"></div>", "use classes"),
        ("<template></template>", "root cannot be a <template>"),
        (
            "<div class=\"hover:bg-red-500\"></div>",
            "need a `bg-*` class",
        ),
        (
            "<div>text<p>and an element</p></div>",
            "both text and elements",
        ),
        ("<div></div><div></div>", "one root element"),
        ("<div><p></div></p>", "expected </p> before </div>"),
        ("<div>", "never closed"),
        ("<div/>", "ignores `/>`"),
        ("</div>", "closes nothing"),
        ("loose <div></div>", "text outside the root element"),
        ("   ", "no element"),
        ("<div id=\"a\"><p id=\"a\"></p></div>", "used twice"),
        ("<div a=\"1\" a=\"2\"></div>", "bad HTML"),
    ];
    for (source, expected) in cases {
        let found = error(source).message;
        assert!(
            found.contains(expected),
            "{source:?} gave {found:?}, not {expected:?}"
        );
    }
}

#[test]
fn half_written_files_are_errors_and_never_panics() {
    let whole = include_str!("../examples/hello.html");
    for end in (0..whole.len()).filter(|&end| whole.is_char_boundary(end)) {
        let _ = compile(&whole[..end], &NoState::table());
    }
    let _ = compile(&"<div>".repeat(100_000), &NoState::table());
}

#[test]
fn flex_1_shares_width_equally_whatever_is_inside() {
    let html = r#"<div class="flex">
        <div id="a" class="flex-1"><span>Delete everything</span></div>
        <div id="b" class="flex-1"><span>.</span></div>
    </div>"#;
    let module = compile(html, &form::Form::table()).unwrap();
    let ui = Headless::new(module, form::Form::default()).unwrap();
    let width = |id| ui.node(id).unwrap().abs_rect.width();
    assert_eq!(width("a"), width("b"));
}
