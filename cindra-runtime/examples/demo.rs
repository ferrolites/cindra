//! The retained UI demo, which doubles as the Phase 1 benchmark.
//!
//! Run release builds only when measuring:
//!
//!   cargo run --release -p cindra-runtime --example demo
//!   cargo run --release -p cindra-runtime --example demo -- --keep-on-minimize
//!
//! Keys: M = print stats, L = toggle per-frame log, 1 = resize to 1080p,
//! 4 = resize to 4K, Esc = quit.

use std::env;
use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::Instant;

use cindra_runtime::render::Painter;
use cindra_runtime::ui::IRect;
use scene::Scene;
use softbuffer::{Context, Rect as DamageRect, Surface};
use vello_cpu::Resources;
use winit::application::ApplicationHandler;
use winit::dpi::PhysicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key, NamedKey};
use winit::window::{Window, WindowId};

type SbSurface = Surface<Arc<Window>, Arc<Window>>;

struct App {
    release_on_minimize: bool,
    started: Instant,
    window: Option<Arc<Window>>,
    surface: Option<SbSurface>,
    size: (u32, u32),
    minimized: bool,
    resources: Resources,
    /// The whole window must be repainted (first frame, resize, restore).
    needs_full: bool,
    first_frame_logged: bool,
    restored_pending_log: bool,
    wakeups: u64,
    scene: Option<Scene>,
    painter: Option<Painter>,
    log_frames: bool,
}

impl App {
    fn new(release_on_minimize: bool) -> Self {
        Self {
            release_on_minimize,
            started: Instant::now(),
            window: None,
            surface: None,
            size: (0, 0),
            minimized: false,
            resources: Resources::new(),
            needs_full: true,
            first_frame_logged: false,
            restored_pending_log: false,
            wakeups: 0,
            scene: None,
            painter: None,
            log_frames: false,
        }
    }

    fn print_stats(&self, tag: &str) {
        let mb = |b: usize| b as f64 / (1024.0 * 1024.0);
        let mem = match probe::sample() {
            Some(m) => format!(
                "private_ws={:.1}MB private_bytes={:.1}MB ws={:.1}MB",
                mb(m.private_working_set),
                mb(m.private_bytes),
                mb(m.working_set)
            ),
            None => "mem=n/a".to_string(),
        };
        let ui_stats = match &self.scene {
            Some(scene) => {
                let s = scene.tree.stats;
                format!(
                    " layouts={} paints={} bands={} damaged_px={} last_paint={:.2}ms last_present={:.2}ms",
                    s.layouts, s.paints, s.bands, s.damaged_px, s.last_paint_ms, s.last_present_ms
                )
            }
            None => String::new(),
        };
        println!(
            "[demo] {tag:<12} size={}x{} {mem} wakeups={} t={:.1}s{ui_stats}",
            self.size.0,
            self.size.1,
            self.wakeups,
            self.started.elapsed().as_secs_f64()
        );
    }

    /// Layout if dirty, then repaint only damaged bands.
    fn paint(&mut self) {
        if self.minimized {
            return;
        }
        let (w, h) = self.size;
        let (Some(_), Some(_)) = (NonZeroU32::new(w), NonZeroU32::new(h)) else {
            return;
        };
        let (Some(scene), Some(surface)) = (self.scene.as_mut(), self.surface.as_mut()) else {
            return;
        };
        let ui = &mut scene.tree;

        let t0 = Instant::now();
        ui.run_layout();

        let pw = w.min(u16::MAX as u32) as u16;
        if self.painter.as_ref().is_none_or(|p| p.width() != pw) {
            self.painter = Some(Painter::new(pw));
            self.needs_full = true;
        }
        let painter = self.painter.as_mut().unwrap();

        let mut buf = surface.buffer_mut().expect("surface buffer");
        // softbuffer only guarantees the previous frame is present when age == 1.
        let age = buf.age();
        let full = self.needs_full || age != 1;
        let dirty = ui.damage.take(self.size);
        let damage = if full {
            Some(IRect::new(0, 0, w as i32, h as i32))
        } else {
            dirty
        };
        let Some(damage) = damage else {
            return; // nothing visible changed
        };

        let bands = painter.paint(ui, &mut self.resources, &mut buf, w as usize, damage);
        let paint_ms = t0.elapsed().as_secs_f64() * 1000.0;

        let t1 = Instant::now();
        let rect = DamageRect {
            x: damage.x0 as u32,
            y: damage.y0 as u32,
            width: NonZeroU32::new(damage.width() as u32).unwrap(),
            height: NonZeroU32::new(damage.height() as u32).unwrap(),
        };
        buf.present_with_damage(&[rect]).expect("surface present");
        let present_ms = t1.elapsed().as_secs_f64() * 1000.0;

        self.needs_full = false;
        ui.stats.paints += 1;
        ui.stats.bands += bands as u64;
        ui.stats.damaged_px += damage.area();
        ui.stats.last_paint_ms = paint_ms;
        ui.stats.last_present_ms = present_ms;
        if self.log_frames {
            println!(
                "[demo] frame bands={bands} damage={}x{}+{}+{} age={age} paint={paint_ms:.2}ms present={present_ms:.2}ms layouts={}",
                damage.width(),
                damage.height(),
                damage.x0,
                damage.y0,
                ui.stats.layouts
            );
        }

        if !self.first_frame_logged {
            self.first_frame_logged = true;
            println!(
                "[demo] first frame after {:.1} ms (age={age})",
                self.started.elapsed().as_secs_f64() * 1000.0
            );
            self.print_stats("first-frame");
        }
        if self.restored_pending_log {
            self.restored_pending_log = false;
            self.print_stats("restored");
        }
    }

    fn request_redraw(&self) {
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    /// Request a redraw if the scene has anything dirty.
    fn kick(&self) {
        if self.scene.as_ref().is_some_and(|s| s.tree.is_dirty()) {
            self.request_redraw();
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let attrs = Window::default_attributes()
            .with_title("Cindra demo")
            .with_inner_size(PhysicalSize::new(1920, 1080));
        let window = Arc::new(event_loop.create_window(attrs).expect("create window"));
        let context = Context::new(window.clone()).expect("softbuffer context");
        let mut surface = Surface::new(&context, window.clone()).expect("softbuffer surface");

        let inner = window.inner_size();
        self.size = (inner.width.max(1), inner.height.max(1));
        surface
            .resize(
                NonZeroU32::new(self.size.0).unwrap(),
                NonZeroU32::new(self.size.1).unwrap(),
            )
            .expect("surface resize");

        self.scene = Some(Scene::demo(self.size));
        self.window = Some(window);
        self.surface = Some(surface);
        self.request_redraw();
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::Resized(size) => {
                let (Some(w), Some(h)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                else {
                    if !self.minimized {
                        self.minimized = true;
                        if self.release_on_minimize {
                            // Drop render buffers and shrink the presentation
                            // surface so we can see what actually comes back.
                            self.painter = None;
                            if let Some(surface) = self.surface.as_mut() {
                                let _ = surface.resize(NonZeroU32::MIN, NonZeroU32::MIN);
                            }
                        }
                        self.print_stats("minimized");
                    }
                    return;
                };
                self.restored_pending_log |= self.minimized;
                self.minimized = false;
                self.size = (size.width, size.height);
                if let Some(surface) = self.surface.as_mut() {
                    surface.resize(w, h).expect("surface resize");
                }
                self.needs_full = true;
                if let Some(scene) = self.scene.as_mut() {
                    scene.tree.resize(size.width, size.height);
                }
                self.request_redraw();
            }

            WindowEvent::RedrawRequested => self.paint(),

            WindowEvent::CursorMoved { position, .. } => {
                if let Some(scene) = self.scene.as_mut() {
                    let (x, y) = (position.x.floor() as i32, position.y.floor() as i32);
                    scene.tree.cursor_moved(x, y);
                    self.kick();
                }
            }
            WindowEvent::CursorLeft { .. } => {
                if let Some(scene) = self.scene.as_mut() {
                    scene.tree.cursor_left();
                    self.kick();
                }
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                if let Some(scene) = self.scene.as_mut() {
                    match state {
                        ElementState::Pressed => scene.tree.press(),
                        ElementState::Released => scene.release(),
                    }
                    self.kick();
                }
            }

            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                match event.logical_key.as_ref() {
                    Key::Named(NamedKey::Escape) => event_loop.exit(),
                    Key::Character("m") | Key::Character("M") => self.print_stats("manual"),
                    Key::Character("l") | Key::Character("L") => {
                        self.log_frames = !self.log_frames;
                        let state = if self.log_frames { "on" } else { "off" };
                        println!("[demo] per-frame log {state}");
                    }
                    Key::Character("1") => {
                        if let Some(window) = &self.window {
                            let _ = window.request_inner_size(PhysicalSize::new(1920, 1080));
                        }
                    }
                    Key::Character("4") => {
                        if let Some(window) = &self.window {
                            let _ = window.request_inner_size(PhysicalSize::new(3840, 2160));
                        }
                    }
                    _ => {}
                }
            }

            _ => {}
        }
    }

    fn about_to_wait(&mut self, _event_loop: &ActiveEventLoop) {
        // Called once per batch of events. With ControlFlow::Wait and nothing
        // happening, this counter must stay flat.
        self.wakeups += 1;
    }
}

fn main() {
    let release_on_minimize = !env::args().any(|a| a == "--keep-on-minimize");

    if cfg!(debug_assertions) {
        println!("[demo] WARNING: debug build. Memory and latency numbers are not valid.");
    }
    println!("[demo] release_on_minimize={release_on_minimize}");
    println!("[demo] keys: M stats | L frame log | 1 = 1080p | 4 = 4K | Esc quit");

    let event_loop = EventLoop::new().expect("event loop");
    event_loop.set_control_flow(ControlFlow::Wait);
    event_loop
        .run_app(&mut App::new(release_on_minimize))
        .expect("run app");
}

/// Process memory probe.
mod probe {

    #[derive(Clone, Copy, Debug)]
    pub struct MemSample {
        /// PrivateWorkingSetSize: private pages currently resident.
        pub private_working_set: usize,
        /// PrivateUsage: private committed bytes.
        pub private_bytes: usize,
        /// WorkingSetSize: all resident pages, including shared ones.
        pub working_set: usize,
    }

    #[cfg(windows)]
    pub fn sample() -> Option<MemSample> {
        use std::mem::{size_of, zeroed};
        use windows_sys::Win32::System::ProcessStatus::{
            GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX2,
        };
        use windows_sys::Win32::System::Threading::GetCurrentProcess;

        // SAFETY: `counters` is a plain-old-data struct, zero-initialised, with `cb`
        // set to its real size. GetProcessMemoryInfo only writes up to `cb` bytes,
        // and PROCESS_MEMORY_COUNTERS_EX2 starts with the PROCESS_MEMORY_COUNTERS
        // layout, so the pointer cast is the documented way to request the EX2 data.
        unsafe {
            let mut counters: PROCESS_MEMORY_COUNTERS_EX2 = zeroed();
            counters.cb = size_of::<PROCESS_MEMORY_COUNTERS_EX2>() as u32;
            let ok = GetProcessMemoryInfo(
                GetCurrentProcess(),
                (&mut counters as *mut PROCESS_MEMORY_COUNTERS_EX2)
                    .cast::<PROCESS_MEMORY_COUNTERS>(),
                counters.cb,
            );
            if ok == 0 {
                return None;
            }
            Some(MemSample {
                private_working_set: counters.PrivateWorkingSetSize as usize,
                private_bytes: counters.PrivateUsage as usize,
                working_set: counters.WorkingSetSize as usize,
            })
        }
    }

    #[cfg(not(windows))]
    pub fn sample() -> Option<MemSample> {
        // Only the Windows probe exists for Phase 1A.
        None
    }
}

/// The demo scene: header, three buttons, and a panel of chips.
mod scene {

    use cindra_runtime::taffy::prelude::*;
    use cindra_runtime::ui::{NodeId, NodeKey, NodeSpec, PaintStyle, Rgb, UiTree};

    #[derive(Clone, Copy, Debug, PartialEq, Eq)]
    pub enum Action {
        TogglePanel,
        AddChip,
        RemoveChip,
    }

    impl Action {
        /// Node payload encoding; 0 means "no action".
        fn payload(self) -> u32 {
            self as u32 + 1
        }

        fn from_payload(p: u32) -> Option<Self> {
            [Self::TogglePanel, Self::AddChip, Self::RemoveChip]
                .into_iter()
                .find(|a| a.payload() == p)
        }
    }

    pub const MAX_CHIPS: usize = 400;

    const ROOT_BG: Rgb = [0x0b, 0x0f, 0x14];
    const HEADER: Rgb = [0x1e, 0x29, 0x3b];
    const PANEL_A: Rgb = [0x16, 0x20, 0x2e];
    const PANEL_B: Rgb = [0x3b, 0x1d, 0x4a];
    const CHIPS: [Rgb; 5] = [
        [0xf9, 0x73, 0x16],
        [0x38, 0xbd, 0xf8],
        [0x4a, 0xde, 0x80],
        [0xfa, 0xcc, 0x15],
        [0xf4, 0x72, 0xb6],
    ];

    fn lighten(c: Rgb, by: u8) -> Rgb {
        c.map(|v| v.saturating_add(by))
    }

    fn darken(c: Rgb, by: u8) -> Rgb {
        c.map(|v| v.saturating_sub(by))
    }

    fn px_size(w: f32, h: f32) -> Size<Dimension> {
        Size {
            width: length(w),
            height: length(h),
        }
    }

    fn gap(v: f32) -> Size<LengthPercentage> {
        Size {
            width: length(v),
            height: length(v),
        }
    }

    fn pad(v: f32) -> Rect<LengthPercentage> {
        Rect {
            left: length(v),
            right: length(v),
            top: length(v),
            bottom: length(v),
        }
    }

    fn spec(key: &mut u64, style: Style, paint: PaintStyle) -> NodeSpec {
        *key += 1;
        NodeSpec {
            key: NodeKey(*key),
            style,
            paint,
            ..Default::default()
        }
    }

    /// The app side of the demo: a generic [`UiTree`] plus what its nodes mean.
    pub struct Scene {
        pub tree: UiTree,
        pub panel: NodeId,
        pub chips: Vec<NodeId>,
        panel_alt: bool,
        next_key: u64,
    }

    impl Scene {
        pub fn demo(size: (u32, u32)) -> Self {
            let mut key = 0;
            let root_spec = spec(
                &mut key,
                Style {
                    flex_direction: FlexDirection::Column,
                    padding: pad(24.0),
                    gap: gap(16.0),
                    ..Default::default()
                },
                PaintStyle::flat(ROOT_BG, 0.0),
            );
            let mut tree = UiTree::new(root_spec, size);
            let root = tree.root();

            let header = Style {
                size: Size {
                    width: auto(),
                    height: length(56.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            };
            tree.add(root, spec(&mut key, header, PaintStyle::flat(HEADER, 12.0)));

            // Layout-only container for the buttons; painted as the root colour.
            let row_style = Style {
                flex_direction: FlexDirection::Row,
                gap: gap(16.0),
                size: Size {
                    width: auto(),
                    height: length(48.0),
                },
                flex_shrink: 0.0,
                ..Default::default()
            };
            let row = tree.add(
                root,
                spec(&mut key, row_style, PaintStyle::flat(ROOT_BG, 0.0)),
            );

            for (action, base) in [
                (Action::TogglePanel, [0x25, 0x63, 0xeb]),
                (Action::AddChip, [0x16, 0xa3, 0x4a]),
                (Action::RemoveChip, [0xdc, 0x26, 0x26]),
            ] {
                let style = Style {
                    size: px_size(140.0, 48.0),
                    flex_shrink: 0.0,
                    ..Default::default()
                };
                let paint = PaintStyle {
                    base,
                    hover: lighten(base, 40),
                    active: darken(base, 40),
                    radius: 10.0,
                };
                let button = NodeSpec {
                    interactive: true,
                    payload: action.payload(),
                    ..spec(&mut key, style, paint)
                };
                tree.add(row, button);
            }

            let panel_style = Style {
                flex_direction: FlexDirection::Row,
                flex_wrap: FlexWrap::Wrap,
                align_content: AlignContent::FLEX_START,
                align_items: AlignItems::FLEX_START,
                flex_grow: 1.0,
                min_size: Size {
                    width: auto(),
                    height: length(0.0),
                },
                padding: pad(16.0),
                gap: gap(8.0),
                ..Default::default()
            };
            let panel = tree.add(
                root,
                spec(&mut key, panel_style, PaintStyle::flat(PANEL_A, 12.0)),
            );

            let mut scene = Self {
                tree,
                panel,
                chips: Vec::new(),
                panel_alt: false,
                next_key: key,
            };
            for _ in 0..12 {
                scene.add_chip();
            }
            scene
        }

        /// Forward a mouse release and run the clicked button's action.
        pub fn release(&mut self) {
            let Some(id) = self.tree.release() else {
                return;
            };
            if let Some(action) = Action::from_payload(self.tree.node(id).payload) {
                self.run_action(action);
            }
        }

        fn run_action(&mut self, action: Action) {
            match action {
                Action::TogglePanel => {
                    self.panel_alt = !self.panel_alt;
                    let c = if self.panel_alt { PANEL_B } else { PANEL_A };
                    self.tree.set_paint(self.panel, PaintStyle::flat(c, 12.0));
                }
                Action::AddChip => self.add_chip(),
                Action::RemoveChip => self.remove_chip(),
            }
        }

        pub fn add_chip(&mut self) {
            if self.chips.len() >= MAX_CHIPS {
                return;
            }
            let c = CHIPS[self.chips.len() % CHIPS.len()];
            let style = Style {
                size: px_size(48.0, 32.0),
                flex_shrink: 0.0,
                ..Default::default()
            };
            let chip = spec(&mut self.next_key, style, PaintStyle::flat(c, 8.0));
            let id = self.tree.add(self.panel, chip);
            self.chips.push(id);
        }

        pub fn remove_chip(&mut self) {
            if let Some(id) = self.chips.pop() {
                self.tree.remove(id);
            }
        }
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use cindra_runtime::ui::IRect;

        fn rect(ui: &Scene, id: NodeId) -> IRect {
            ui.tree.node(id).abs_rect
        }

        fn children(ui: &Scene, id: NodeId) -> Vec<NodeId> {
            ui.tree.node(id).children.clone()
        }

        #[test]
        fn demo_layout_rects() {
            let mut ui = Scene::demo((1280, 720));
            assert!(ui.tree.run_layout());
            assert!(!ui.tree.run_layout(), "second run is a no-op");

            assert_eq!(rect(&ui, ui.tree.root()), IRect::new(0, 0, 1280, 720));
            let kids = children(&ui, ui.tree.root());
            assert_eq!(rect(&ui, kids[0]), IRect::new(24, 24, 1256, 80)); // header
            assert_eq!(rect(&ui, kids[1]), IRect::new(24, 96, 1256, 144)); // button row
            // flex_grow panel fills the rest, down to the bottom padding.
            assert_eq!(rect(&ui, ui.panel), IRect::new(24, 160, 1256, 696));

            let btns = children(&ui, kids[1]);
            assert_eq!(rect(&ui, btns[0]), IRect::new(24, 96, 164, 144));
            assert_eq!(rect(&ui, btns[1]), IRect::new(180, 96, 320, 144));
            assert_eq!(rect(&ui, btns[2]), IRect::new(336, 96, 476, 144));

            // First chip sits inside panel padding; second is one gap right.
            assert_eq!(rect(&ui, ui.chips[0]), IRect::new(40, 176, 88, 208));
            assert_eq!(rect(&ui, ui.chips[1]), IRect::new(96, 176, 144, 208));
        }

        #[test]
        fn chips_wrap_and_panel_grows_with_window() {
            let mut ui = Scene::demo((1280, 720));
            for _ in 0..12 {
                ui.add_chip(); // 24 total; 21 fit per row at this width
            }
            ui.tree.run_layout();
            let first = rect(&ui, ui.chips[0]);
            let last_in_row = rect(&ui, ui.chips[20]);
            let wrapped = rect(&ui, ui.chips[21]);
            assert_eq!(last_in_row.y0, first.y0);
            assert_eq!(wrapped.x0, first.x0);
            assert_eq!(wrapped.y0, first.y0 + 32 + 8);

            ui.tree.resize(1280, 900);
            assert!(ui.tree.run_layout());
            assert_eq!(rect(&ui, ui.panel).y1, 900 - 24);

            // Narrower window reflows: fewer chips per row.
            ui.tree.resize(640, 900);
            ui.tree.run_layout();
            assert!(rect(&ui, ui.chips[23]).y0 > wrapped.y0);
        }

        #[test]
        fn add_remove_chip_damage_and_hover() {
            let mut ui = Scene::demo((1280, 720));
            ui.tree.run_layout();
            ui.tree.damage.take(ui.tree.size());

            ui.add_chip();
            assert!(ui.tree.is_dirty());
            ui.tree.run_layout();
            let d = ui
                .tree
                .damage
                .take(ui.tree.size())
                .expect("damage after add");
            assert!(d.intersects(&rect(&ui, *ui.chips.last().unwrap())));

            let removed = rect(&ui, *ui.chips.last().unwrap());
            ui.remove_chip();
            ui.tree.run_layout();
            let d = ui
                .tree
                .damage
                .take(ui.tree.size())
                .expect("damage after remove");
            assert!(d.intersects(&removed));

            // Hover over a button damages exactly that button (+pad).
            let row = children(&ui, ui.tree.root())[1];
            let btn = children(&ui, row)[0];
            let r = rect(&ui, btn);
            ui.tree.cursor_moved(r.x0 + 5, r.y0 + 5);
            assert_eq!(ui.tree.hover(), Some(btn));
            assert_eq!(ui.tree.damage.take(ui.tree.size()), Some(r.expand(2)));
            ui.tree.cursor_moved(r.x0 + 6, r.y0 + 6); // same node: no new damage
            assert!(ui.tree.damage.is_empty());
        }

        #[test]
        fn click_runs_action_only_on_same_node() {
            let mut ui = Scene::demo((1280, 720));
            ui.tree.run_layout();
            let row = children(&ui, ui.tree.root())[1];
            let btns = children(&ui, row);
            let add = rect(&ui, btns[1]);
            let n = ui.chips.len();

            ui.tree.cursor_moved(add.x0 + 5, add.y0 + 5);
            ui.tree.press();
            ui.release();
            assert_eq!(ui.chips.len(), n + 1);

            // Press on one button, release on another: no click.
            let rm = rect(&ui, btns[2]);
            ui.tree.cursor_moved(add.x0 + 5, add.y0 + 5);
            ui.tree.press();
            ui.tree.cursor_moved(rm.x0 + 5, rm.y0 + 5);
            ui.release();
            assert_eq!(ui.chips.len(), n + 1);
        }
    }
}
