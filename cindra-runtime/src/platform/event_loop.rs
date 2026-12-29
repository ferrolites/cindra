//! The `winit` event loop. It waits when idle and repaints only damaged areas.

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use cindra_ir::IrModule;
use softbuffer::{Context, Surface as SbSurface};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalPosition, LogicalSize, PhysicalSize};
use winit::event::{ElementState, Ime, KeyEvent, MouseButton, MouseScrollDelta, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key, ModifiersState, NamedKey};
use winit::window::{Window, WindowId};

use super::clipboard::Clipboard;
use super::frame::Frame;
use super::window::{PlatformError, WindowConfig};
use crate::handle::Jobs;
use crate::state::UiState;
use crate::ui::IRect;
use crate::ui::{Edit, Motion};
use crate::view::ClipboardRequest;
use crate::view::{Input, Update, View};

/// Two presses this close in time and place are a double click.
const DOUBLE_CLICK: Duration = Duration::from_millis(500);
const DOUBLE_CLICK_SLOP: f64 = 4.0;

/// How far one notch of a mouse wheel scrolls, in pixels.
const LINE_PIXELS: f32 = 40.0;

/// What other threads send the window.
enum Message {
    Reload(IrModule),
    /// Jobs are waiting in the queue.
    Jobs,
}

/// Hands an open window a new module, from any thread.
#[derive(Clone)]
pub struct Reloader(EventLoopProxy<Message>);

impl Reloader {
    /// Sends the module to the window, which wakes, swaps it in and keeps the
    /// app's data and what was on screen. A module the app cannot use is reported
    /// and the old one stays. Returns false once the window has closed.
    pub fn reload(&self, module: IrModule) -> bool {
        self.0.send_event(Message::Reload(module)).is_ok()
    }
}

/// Opens a window and drives the view until it closes.
pub fn run<S: UiState>(view: View<S>, config: WindowConfig) -> Result<(), PlatformError> {
    let (_, jobs) = Jobs::new();
    run_reloadable(view, config, jobs, |_| {})
}

/// [`run`], which also runs the `jobs` that other threads queue and gives `start` the
/// means to replace the module while the window is open. `start` is called once,
/// before the loop begins, and would typically start a thread that watches files.
pub fn run_reloadable<S: UiState>(
    view: View<S>,
    config: WindowConfig,
    jobs: Jobs<S>,
    start: impl FnOnce(Reloader),
) -> Result<(), PlatformError> {
    let event_loop = EventLoop::<Message>::with_user_event()
        .build()
        .map_err(|e| PlatformError::EventLoop(e.to_string()))?;
    event_loop.set_control_flow(ControlFlow::Wait);
    start(Reloader(event_loop.create_proxy()));
    let proxy = event_loop.create_proxy();
    jobs.on_waiting(move || {
        // It fails only once the loop has ended, and the queue closes then too.
        let _ = proxy.send_event(Message::Jobs);
    });

    warn_undrawn(&view);
    let mut host = Host {
        view,
        jobs,
        config,
        window: None,
        surface: None,
        pending: None,
        failure: None,
        modifiers: ModifiersState::empty(),
        caret: None,
        clipboard: Clipboard::default(),
        scale: 1.0,
        pointer: (0.0, 0.0),
        pressed: None,
    };
    event_loop
        .run_app(&mut host)
        .map_err(|e| PlatformError::EventLoop(e.to_string()))?;
    host.failure.map_or(Ok(()), Err)
}

/// Says so when the screen has a canvas the app does not draw, which otherwise just
/// looks empty.
fn warn_undrawn<S: UiState>(view: &View<S>) {
    if view.has_gpu_canvas() {
        eprintln!("cindra: error: GPU canvases are not supported yet");
    }
    let count = view.undrawn_canvases();
    if count > 0 {
        eprintln!(
            "cindra: nothing draws {count} <canvas> on this screen; \
             give a drawing function and the canvas's `id` to `Window::canvas`"
        );
    }
}

struct Host<S: UiState> {
    view: View<S>,
    /// What other threads want done to the app.
    jobs: Jobs<S>,
    config: WindowConfig,
    window: Option<Arc<Window>>,
    surface: Option<SbSurface<Arc<Window>, Arc<Window>>>,
    /// What changed since the last paint.
    pending: Option<IRect>,
    /// Set when something failed badly enough to close the window.
    failure: Option<PlatformError>,
    /// Which of Shift, Control and the rest are held.
    modifiers: ModifiersState,
    /// The caret the input method was last told about. `None` while it is off.
    caret: Option<IRect>,
    clipboard: Clipboard,
    /// The display's scale factor. Everything given to the view is divided by it.
    scale: f64,
    /// Where the pointer is.
    pointer: (f64, f64),
    /// When and where the last press was, to notice a double click.
    pressed: Option<(Instant, (f64, f64))>,
}

impl<S: UiState> Host<S> {
    fn fail(&mut self, event_loop: &ActiveEventLoop, error: PlatformError) {
        self.failure = Some(error);
        event_loop.exit();
    }

    /// Gives the view an event and shows what it did.
    fn dispatch(&mut self, input: Input) {
        let update = self.view.handle(input);
        self.show(update);
    }

    /// Reports what went wrong and remembers what needs repainting.
    fn show(&mut self, update: Update) {
        for error in &update.errors {
            eprintln!("cindra: {error}");
        }
        if let Some(damage) = update.damage {
            self.add_damage(damage);
        }
        self.follow_caret();
        if let Some(request) = update.clipboard {
            self.use_clipboard(request);
        }
    }

    fn use_clipboard(&mut self, request: ClipboardRequest) {
        match request {
            ClipboardRequest::Copy(text) => {
                self.clipboard.set_text(&text);
            }
            ClipboardRequest::Cut(text) => {
                if self.clipboard.set_text(&text) {
                    self.dispatch(Input::Edit(Edit::DeleteSelection));
                }
            }
            ClipboardRequest::Paste => {
                if let Some(text) = self.clipboard.text() {
                    self.dispatch(Input::Paste(text));
                }
            }
        }
    }

    /// A press of the main button, which may extend a selection or be the second
    /// of a double click.
    fn press(&mut self) {
        if self.modifiers.shift_key() {
            self.dispatch(Input::PointerShiftPressed);
            return;
        }
        let now = Instant::now();
        let double = self.pressed.take().is_some_and(|(at, (x, y))| {
            now.duration_since(at) < DOUBLE_CLICK
                && (self.pointer.0 - x).abs() <= DOUBLE_CLICK_SLOP
                && (self.pointer.1 - y).abs() <= DOUBLE_CLICK_SLOP
        });
        self.dispatch(Input::PointerPressed);
        if double {
            self.dispatch(Input::DoubleClick);
        } else {
            self.pressed = Some((now, self.pointer));
        }
    }

    /// Copy, cut and paste, which need the operating system's clipboard. Returns
    /// false for any other key.
    fn clipboard_key(&mut self, event: &KeyEvent) -> bool {
        let shortcut = self.modifiers.control_key() || self.modifiers.super_key();
        // AltGr arrives as Control and Alt together, and types characters.
        if !shortcut || self.modifiers.alt_key() || event.state != ElementState::Pressed {
            return false;
        }
        let Key::Character(key) = &event.logical_key else {
            return false;
        };
        let selected = self
            .view
            .selected_text()
            .filter(|text| !text.is_empty())
            .map(str::to_string);
        let request = match key.to_ascii_lowercase().as_str() {
            "c" => selected.map(ClipboardRequest::Copy),
            "x" => selected.map(ClipboardRequest::Cut),
            "v" => Some(ClipboardRequest::Paste),
            _ => return false,
        };
        if let Some(request) = request {
            self.use_clipboard(request);
        }
        true
    }

    /// Turns the input method on while an input has the keys, and tells it where
    /// the caret is.
    fn follow_caret(&mut self) {
        let caret = self.view.caret_area();
        let Some(window) = &self.window else {
            return;
        };
        if caret == self.caret {
            return;
        }
        if caret.is_some() != self.caret.is_some() {
            window.set_ime_allowed(caret.is_some());
        }
        if let Some(area) = caret {
            window.set_ime_cursor_area(
                LogicalPosition::new(area.x0, area.y0),
                LogicalSize::new(area.width().max(1), area.height().max(1)),
            );
        }
        self.caret = caret;
    }

    /// Takes the window's size and scale factor to the view.
    fn fit(&mut self, size: PhysicalSize<u32>) {
        let Some(window) = &self.window else {
            return;
        };
        self.scale = window.scale_factor();
        self.view.set_scale(self.scale as f32);
        let logical = |n: u32| (f64::from(n) / self.scale).ceil() as u32;
        self.dispatch(Input::Resized {
            width: logical(size.width),
            height: logical(size.height),
        });
        self.add_damage(self.view.full_damage());
    }

    fn add_damage(&mut self, damage: IRect) {
        self.pending = Some(self.pending.map_or(damage, |p| p.union(&damage)));
        if let Some(window) = &self.window {
            window.request_redraw();
        }
    }

    fn paint(&mut self) {
        let Some(damage) = self.pending.take() else {
            return;
        };
        let (Some(window), Some(surface)) = (&self.window, &mut self.surface) else {
            return;
        };
        let size = window.inner_size();
        if size.width == 0 || size.height == 0 {
            self.pending = Some(damage); // minimised: paint when it comes back
            return;
        }
        match surface.buffer_mut() {
            Ok(buffer) => {
                let mut frame = Frame::new(buffer, (size.width, size.height));
                self.view.paint(&mut frame, damage);
            }
            Err(error) => eprintln!("cindra: no buffer to draw into: {error}"),
        }
    }
}

impl<S: UiState> ApplicationHandler<Message> for Host<S> {
    fn user_event(&mut self, _event_loop: &ActiveEventLoop, message: Message) {
        let module = match message {
            Message::Reload(module) => module,
            Message::Jobs => {
                let update = self.view.run_jobs(&self.jobs);
                return self.show(update);
            }
        };
        let started = Instant::now();
        match self.view.replace_module(module) {
            Ok(update) => {
                if let Some(damage) = update.damage {
                    self.add_damage(damage);
                }
                self.follow_caret();
                warn_undrawn(&self.view);
                eprintln!(
                    "cindra: reloaded in {:.1} ms",
                    started.elapsed().as_secs_f64() * 1000.0
                );
            }
            Err(error) => eprintln!("cindra: not reloaded: {error}"),
        }
    }

    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let (width, height) = self.config.size;
        let mut attributes = Window::default_attributes()
            .with_title(self.config.title.as_str())
            .with_inner_size(LogicalSize::new(width, height));
        if let Some((width, height)) = self.config.min_size {
            attributes = attributes.with_min_inner_size(LogicalSize::new(width, height));
        }

        let window = match event_loop.create_window(attributes) {
            Ok(window) => Arc::new(window),
            Err(error) => return self.fail(event_loop, PlatformError::Window(error.to_string())),
        };
        let surface = Context::new(window.clone())
            .and_then(|context| SbSurface::new(&context, window.clone()))
            .map_err(|e| PlatformError::Surface(e.to_string()));
        let mut surface = match surface {
            Ok(surface) => surface,
            Err(error) => return self.fail(event_loop, error),
        };

        let inner = window.inner_size();
        let (width, height) = (inner.width.max(1), inner.height.max(1));
        let resized = surface.resize(
            NonZeroU32::new(width).expect("at least 1"),
            NonZeroU32::new(height).expect("at least 1"),
        );
        if let Err(error) = resized {
            return self.fail(event_loop, PlatformError::Surface(error.to_string()));
        }

        self.window = Some(window);
        self.surface = Some(surface);
        self.fit(inner);
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),

            WindowEvent::Resized(size) => {
                // Zero means minimised: keep everything and wait.
                let (Some(width), Some(height)) =
                    (NonZeroU32::new(size.width), NonZeroU32::new(size.height))
                else {
                    return;
                };
                if let Some(surface) = self.surface.as_mut()
                    && let Err(error) = surface.resize(width, height)
                {
                    return self.fail(event_loop, PlatformError::Surface(error.to_string()));
                }
                self.fit(size);
            }

            // A resize usually follows, but not if the size in pixels is the same.
            WindowEvent::ScaleFactorChanged { .. } => {
                if let Some(size) = self.window.as_ref().map(|window| window.inner_size()) {
                    self.fit(size);
                }
            }

            WindowEvent::CursorMoved { position, .. } => {
                self.pointer = (position.x / self.scale, position.y / self.scale);
                self.dispatch(Input::PointerMoved {
                    x: self.pointer.0.floor() as i32,
                    y: self.pointer.1.floor() as i32,
                });
            }
            WindowEvent::CursorLeft { .. } => self.dispatch(Input::PointerLeft),
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => match state {
                ElementState::Pressed => self.press(),
                ElementState::Released => self.dispatch(Input::PointerReleased),
            },
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Right,
                ..
            } => self.dispatch(Input::ContextMenu),

            WindowEvent::MouseWheel { delta, .. } => {
                // A notch is a few lines; the sign is flipped, because turning the
                // wheel up moves the content down.
                let dy = match delta {
                    MouseScrollDelta::LineDelta(_, lines) => -(lines * LINE_PIXELS),
                    MouseScrollDelta::PixelDelta(position) => -(position.y / self.scale) as f32,
                };
                self.dispatch(Input::Wheel {
                    dy: dy.round() as i32,
                });
            }

            WindowEvent::ModifiersChanged(modifiers) => self.modifiers = modifiers.state(),
            WindowEvent::KeyboardInput { event, .. } => {
                if self.clipboard_key(&event) {
                    return;
                }
                for input in key_inputs(&event, self.modifiers) {
                    self.dispatch(input);
                }
            }

            WindowEvent::Ime(Ime::Preedit(text, cursor)) => {
                self.dispatch(Input::Compose { text, cursor });
            }
            WindowEvent::Ime(Ime::Commit(text)) => self.dispatch(Input::Commit(text)),

            WindowEvent::RedrawRequested => self.paint(),
            _ => {}
        }
    }
}

/// What a key press means to the runtime.
fn key_inputs(event: &KeyEvent, modifiers: ModifiersState) -> Vec<Input> {
    if event.state != ElementState::Pressed {
        return Vec::new();
    }
    // Command on a Mac, Control elsewhere.
    let shortcut = modifiers.control_key() || modifiers.super_key();
    let word = modifiers.control_key() || modifiers.alt_key();
    let select = modifiers.shift_key();
    let go = |to| Input::Edit(Edit::Move { to, select });

    let input = match &event.logical_key {
        Key::Named(NamedKey::Tab) => Input::FocusNext,
        // Holding it must not send a message over and over.
        Key::Named(NamedKey::Enter) if event.repeat => return Vec::new(),
        Key::Named(NamedKey::Enter) => Input::Enter,
        Key::Named(NamedKey::Escape) => Input::Dismiss,
        Key::Character(c) if shortcut && c.eq_ignore_ascii_case("z") => {
            Input::Edit(if select { Edit::Redo } else { Edit::Undo })
        }
        Key::Character(c) if shortcut && c.eq_ignore_ascii_case("y") => Input::Edit(Edit::Redo),
        Key::Named(NamedKey::Backspace) => Input::Edit(Edit::Backspace { word }),
        Key::Named(NamedKey::Delete) => Input::Edit(Edit::Delete { word }),
        Key::Named(NamedKey::ArrowLeft) => go(if word { Motion::WordLeft } else { Motion::Left }),
        Key::Named(NamedKey::ArrowRight) => go(if word {
            Motion::WordRight
        } else {
            Motion::Right
        }),
        Key::Named(NamedKey::Home) => go(Motion::Start),
        Key::Named(NamedKey::End) => go(Motion::End),
        Key::Character(c) if shortcut && c.eq_ignore_ascii_case("a") => {
            Input::Edit(Edit::SelectAll)
        }
        // AltGr arrives as Control and Alt together, and does type characters.
        _ if shortcut && !modifiers.alt_key() => return Vec::new(),
        _ => {
            let text = event.text.as_deref().unwrap_or_default();
            return text
                .chars()
                .filter(|c| !c.is_control())
                .map(Input::Char)
                .collect();
        }
    };
    vec![input]
}
