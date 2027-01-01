mod bar;
mod command;
mod control;
mod native_tabs;
mod reload;
mod tab_motion;
mod wayland_drag;
use apus::{config, theme::Theme};
use command::Command;
mod keyboard;
mod layout;
mod pointer;
mod shell;
mod window;

use apus::{CELL_HEIGHT, CELL_WIDTH, CellSize, motion};
use bar::{Bar, Labels};
use layout::*;
use pointer::{Action, Context, Pointer};
use std::collections::HashMap;
use std::time::Instant;

use alacritty_terminal::{
    Term,
    event::{Event, EventListener, WindowSize},
    event_loop::{EventLoopSender, Msg},
    grid::{Dimensions, Scroll},
    index::{Column, Line, Point as GridPoint, Side},
    selection::Selection,
    sync::FairMutex,
    term::TermMode,
    tty,
};
use std::sync::{
    Arc, Mutex, OnceLock,
    atomic::{AtomicUsize, Ordering},
};
use winit::{
    application::ApplicationHandler,
    dpi::{PhysicalPosition, PhysicalSize},
    event::{Ime, KeyEvent, MouseButton, MouseScrollDelta, TouchPhase, WindowEvent},
    event_loop::{ActiveEventLoop, EventLoop, EventLoopProxy},
    keyboard::{Key, KeyCode, ModifiersState, NamedKey, PhysicalKey},
    platform::x11::WindowAttributesExtX11,
    window::{CursorIcon, Icon, Window, WindowId},
};

type Point = PhysicalPosition<f64>;
enum UserEvent {
    Reload(Arc<config::Config>),
    Terminal(Id, Event),
    Control(control::Request),
}
type Events = EventLoopProxy<UserEvent>;

#[derive(Clone, Copy, PartialEq)]
struct Size(usize, usize, CellSize);
impl Size {
    fn from(p: PhysicalSize<u32>, cell: CellSize) -> Self {
        Self(
            (p.width / cell.width()).max(2) as usize,
            (p.height / cell.height()).max(1) as usize,
            cell,
        )
    }
    fn pty(&self) -> WindowSize {
        WindowSize {
            num_cols: self.0 as u16,
            num_lines: self.1 as u16,
            cell_width: self.2.width() as u16,
            cell_height: self.2.height() as u16,
        }
    }
}
impl Dimensions for Size {
    fn columns(&self) -> usize {
        self.0
    }
    fn screen_lines(&self) -> usize {
        self.1
    }
    fn total_lines(&self) -> usize {
        self.1
    }
}

// The terminal is created before its PTY channel. Connect the two before
// starting the reader so protocol replies never need a window event.
struct Replies {
    tx: OnceLock<EventLoopSender>,
    size: Mutex<WindowSize>,
}

#[derive(Clone)]
struct Proxy {
    replies: Arc<Replies>,
    id: Id,
    events: Events,
    wakeups: Arc<AtomicUsize>,
}
impl EventListener for Proxy {
    fn send_event(&self, event: Event) {
        if let Some(tx) = self.replies.tx.get() {
            match event {
                Event::PtyWrite(text) => return send_input(tx, text),
                Event::TextAreaSizeRequest(format) => {
                    let size = *self.replies.size.lock().unwrap();
                    return send_input(tx, format(size));
                }
                _ => {}
            }
        }
        // One queued redraw covers the whole burst.
        if matches!(event, Event::Wakeup) && self.wakeups.fetch_add(1, Ordering::Relaxed) != 0 {
            return;
        }
        let _ = self.events.send_event(UserEvent::Terminal(self.id, event));
    }
}
fn send_input(tx: &EventLoopSender, text: String) {
    let _ = tx.send(Msg::Input(text.into_bytes().into()));
}

struct Session {
    replies: Arc<Replies>,
    _hooks: Option<tempfile::TempDir>,
    window: Arc<Window>,
    title: String,
    size: Size,
    wakeups: Arc<AtomicUsize>,
    term: Arc<FairMutex<Term<Proxy>>>,
    tx: EventLoopSender,
    mods: ModifiersState,
    pointer: Pointer,
    motion: motion::Motion,
}
impl Session {
    fn write(&self, s: String) {
        send_input(&self.tx, s);
    }
    fn scroll(&mut self, s: Scroll) {
        let mut term = self.term.lock();
        // Normal typing will already request a frame on PTY output.
        if matches!(s, Scroll::Bottom) && self.motion.at_bottom(&term) {
            return;
        }
        self.motion.scroll(&mut term, s, Instant::now());
        drop(term);
        self.window.request_redraw()
    }
    fn pointer_event(&mut self, event: WindowEvent) {
        let ctx = {
            let term = self.term.lock();
            Context {
                mode: *term.mode(),
                size: Size(term.columns(), term.screen_lines(), self.size.2),
                mods: self.mods,
            }
        };
        let action = match event {
            WindowEvent::CursorMoved { position, .. } => self.pointer.moved(ctx, position),
            WindowEvent::MouseInput { state, button, .. } => {
                self.pointer.button(ctx, button, state.is_pressed())
            }
            WindowEvent::MouseWheel { delta, phase, .. } => self.pointer.wheel(ctx, delta, phase),
            WindowEvent::Touch(t) => self.pointer.touch(ctx, t.id, t.phase, t.location),
            _ => return,
        };
        match action {
            Action::Select { position, start } => {
                let mut term = self.term.lock();
                let (offset, skip) = self.motion.viewport(
                    term.grid().display_offset(),
                    term.history_size(),
                    Instant::now(),
                );
                let width = self.size.2.width() as usize;
                let height = self.size.2.height() as usize;
                let x = position.x as usize;
                let y = (position.y as usize).min(term.screen_lines() * height - 1);
                let line = Line(((y + skip as usize) / height) as i32 - offset);
                let col = Column((x / width).min(term.columns() - 1));
                let point = GridPoint::new(line, col);
                let side = if x >= col.0 * width + width / 2 {
                    Side::Right
                } else {
                    Side::Left
                };
                if let Some(kind) = start {
                    term.selection = Some(Selection::new(kind, point, side));
                } else if let Some(selection) = &mut term.selection {
                    selection.update(point, side);
                }
                drop(term);
                self.window.request_redraw();
            }
            Action::Send(bytes) if !bytes.is_empty() => {
                let _ = self.tx.send(Msg::Input(bytes.into()));
            }
            Action::History(MouseScrollDelta::LineDelta(_, y)) if y != 0. => {
                self.scroll(Scroll::Delta((y * 3.).round() as i32))
            }
            Action::History(MouseScrollDelta::PixelDelta(p)) if p.y != 0. => {
                self.motion
                    .pan(&mut self.term.lock(), p.y as f32, Instant::now());
                self.window.request_redraw();
            }
            _ => {}
        }
    }
    fn keyboard(&mut self, event: KeyEvent) {
        use NamedKey::*;
        let key = event.logical_key.as_ref();
        if self.mods.shift_key() {
            match key {
                Key::Named(PageUp) => return self.scroll(Scroll::PageUp),
                Key::Named(PageDown) => return self.scroll(Scroll::PageDown),
                _ => {}
            }
        }
        let mut term = self.term.lock();
        let app = term.mode().contains(TermMode::APP_CURSOR);
        let Some(text) = keyboard::encode(
            event.logical_key.as_ref(),
            event.text.as_deref(),
            self.mods,
            app,
        ) else {
            return;
        };
        let now = Instant::now();
        let typing = matches!(
            key,
            Key::Character(_) | Key::Named(Space | Backspace | Delete | Enter | Tab)
        );
        self.motion.keyboard_input(typing, now);
        let redraw = !self.motion.at_bottom(&term);
        if matches!(
            key,
            Key::Named(Home | End | PageUp | PageDown | ArrowLeft | ArrowRight)
        ) {
            self.motion.navigate(&mut term, now);
        } else if redraw {
            self.motion.scroll(&mut term, Scroll::Bottom, now);
        }
        drop(term);
        self.write(text);
        // At the live edge wait for the PTY response before drawing.
        if redraw {
            self.window.request_redraw();
        }
    }
    fn new(
        window: Arc<Window>,
        proxy: Proxy,
        size: Size,
        initial: bool,
        control: Option<&tempfile::TempDir>,
    ) -> std::io::Result<Self> {
        let mut args = initial
            .then(|| std::env::args().skip(1))
            .into_iter()
            .flatten();
        let program = args.next();
        let args: Vec<_> = args.collect();
        let shell = program.clone().or_else(|| std::env::var("SHELL").ok());
        let fish = shell
            .as_deref()
            .is_some_and(|path| std::path::Path::new(path).ends_with("fish"));
        let interactive_shell = shell
            .as_deref()
            .is_some_and(|s| matches!(s.rsplit('/').next(), Some("bash" | "zsh" | "fish")));
        let config = alacritty_terminal::term::Config {
            shell_width: if fish {
                alacritty_terminal::term::ShellWidth::Fish
            } else {
                alacritty_terminal::term::ShellWidth::Native
            },
            ..Default::default()
        };
        let term = Arc::new(FairMutex::new(Term::new(config, &size, proxy.clone())));
        let mut options = tty::Options::default();
        options
            .env
            .insert("TERM_PROGRAM".into(), env!("CARGO_PKG_NAME").into());
        options.env.insert(
            "TERM_PROGRAM_VERSION".into(),
            env!("CARGO_PKG_VERSION").into(),
        );
        options.env.insert("TERM".into(), "xterm-256color".into());
        options.env.insert("COLORTERM".into(), "truecolor".into());
        options.env.insert("APUS_PANE".into(), proxy.id.to_string());
        let socket = control
            .map(|dir| dir.path().join("control"))
            .unwrap_or_default();
        options
            .env
            .insert("APUS_SOCKET".into(), socket.to_string_lossy().into_owned());
        let hooks = if interactive_shell {
            shell::install(&mut options.env)
                .map_err(|err| eprintln!("Apus: shell integration: {err}"))
                .ok()
        } else {
            None
        };
        if fish && (hooks.is_none() || args.iter().any(|s| s == "--no-config" || s == "-N")) {
            // Queue before any explicit -C options so those can override our presets.
            let init = ["-C".to_owned(), include_str!("emoji.fish").to_owned()];
            options.shell = Some(tty::Shell::new(
                shell.unwrap(),
                init.into_iter().chain(args).collect(),
            ));
        } else if let Some(program) = program {
            options.shell = Some(tty::Shell::new(program, args))
        }
        let pty = tty::new(&options, size.pty(), 0)?;
        if interactive_shell {
            term.lock().track_shell(pty.file().try_clone()?);
        }
        let io = alacritty_terminal::event_loop::EventLoop::new(
            term.clone(),
            proxy.clone(),
            pty,
            true,
            false,
        )?;
        let tx = io.channel();
        proxy
            .replies
            .tx
            .set(tx.clone())
            .unwrap_or_else(|_| unreachable!());
        io.spawn();
        window.request_redraw();
        Ok(Self {
            _hooks: hooks,
            window,
            term,
            tx,
            size,
            replies: proxy.replies,
            wakeups: proxy.wakeups,
            title: String::new(),
            pointer: Default::default(),
            mods: Default::default(),
            motion: motion::Motion::with_cell(size.2),
        })
    }
    fn resize(&mut self, size: Size) {
        if self.size == size {
            return;
        }
        self.size = size;
        self.motion = motion::Motion::with_cell(size.2);
        let mut term = self.term.lock();
        term.resize(size);
        *self.replies.size.lock().unwrap() = size.pty();
        let _ = self.tx.send(Msg::Resize(size.pty()));
    }
}
impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.tx.send(Msg::Shutdown);
    }
}
struct Frame {
    cell: CellSize,
    zoom_delta: f64,
    command: Option<Command>,
    error_dismissed: bool,
    window: Arc<Window>,
    gpu: Option<window::Gpu>,
    retry_after: Option<Instant>,
    tabs: Tabs,
    tab_motion: tab_motion::TabMotion,
    size: PhysicalSize<u32>,
    panes: Vec<Pane>,
    mods: ModifiersState,
    cursor: Point,
    capture: Option<Id>,
    hint: Option<Place>,
    split_preview: Option<apus::Rect>,
}
impl Frame {
    fn new(
        el: &ActiveEventLoop,
        pos: Option<PhysicalPosition<i32>>,
    ) -> Result<Self, winit::error::OsError> {
        Self::create(el, pos, PhysicalSize::new(1020, 702), true)
    }
    fn create(
        el: &ActiveEventLoop,
        pos: Option<PhysicalPosition<i32>>,
        size: PhysicalSize<u32>,
        decorated: bool,
    ) -> Result<Self, winit::error::OsError> {
        let icon = Icon::from_rgba(include_bytes!("../icons/apus-64.rgba").to_vec(), 64, 64)
            .expect("invalid embedded Apus icon");
        let mut attrs = Window::default_attributes()
            .with_decorations(decorated)
            .with_override_redirect(!decorated)
            .with_title("Apus")
            .with_name("apus", "apus")
            .with_window_icon(Some(icon))
            .with_inner_size(size);
        if let Some(p) = pos {
            attrs = attrs.with_position(p)
        }
        let window = Arc::new(el.create_window(attrs)?);
        window.set_ime_allowed(true);
        // Attach a dragged toplevel before its first presentation. Defer
        // Vulkan setup to draw() so it doesn't stall the compositor grab.
        let gpu = decorated.then(|| {
            pollster::block_on(window::Gpu::new(window.clone())).expect("Vulkan device required")
        });
        Ok(Self {
            cell: config::active().cell,
            zoom_delta: 0.,
            command: None,
            error_dismissed: false,
            size: gpu
                .as_ref()
                .map_or_else(|| window.inner_size(), window::Gpu::size),
            window,
            gpu,
            retry_after: None,
            tabs: Tabs {
                hide_bar: !config::get().show_tabs,
                ..Default::default()
            },
            tab_motion: Default::default(),
            panes: vec![],
            mods: Default::default(),
            cursor: Default::default(),
            capture: None,
            hint: None,
            split_preview: None,
        })
    }
    fn bar(&self) -> Bar {
        Bar::new(&self.tabs, self.size.width)
    }
    fn close_target(&self, p: Point) -> Option<Id> {
        if p.x < 0. || !self.tabs.on_bar(p.y) {
            return None;
        }
        let bar = self.bar();
        let (i, local) = self.tab_motion.hit(&bar, p.x as u32)?;
        bar.close_hit(local).map(|_| self.tabs.list[i].focus)
    }
    fn pane(&self, p: Point) -> Option<Pane> {
        self.panes.iter().copied().find(|pane| {
            let r = pane.body;
            let top = if self.tabs.current().split() {
                r.y - CELL_HEIGHT
            } else {
                r.y
            };
            p.x >= r.x as f64
                && p.x < (r.x + r.width) as f64
                && p.y >= top as f64
                && p.y < (r.y + r.height) as f64
        })
    }
    fn place(&self, p: Point) -> Option<Place> {
        if self.tabs.on_bar(p.y) {
            return Some(Place::Bar(self.bar().insertion(p.x as u32)));
        }
        let pane = self.pane(p)?;
        let side = pane.side(p.x as u32, (p.y as u32).max(pane.body.y));
        Some(Place::Split(pane.id, side))
    }
    fn zoom(&mut self, steps: i32, sessions: &mut HashMap<Id, Session>) {
        let cell = if steps == 0 {
            config::active().cell
        } else {
            self.cell.zoom(steps)
        };
        if self.cell != cell {
            self.cell = cell;
            self.sync(sessions);
        }
    }
    fn sync(&mut self, sessions: &mut HashMap<Id, Session>) {
        let (w, h) = self.tabs.minimum();
        self.window
            .set_min_inner_size(Some(PhysicalSize::new(w, h)));
        self.panes = self.tabs.panes(self.size.width, self.size.height);
        for (&id, s) in sessions.iter_mut() {
            if self.tabs.index(id).is_some() && s.window.id() != self.window.id() {
                s.window = self.window.clone();
                s.pointer = Default::default();
            }
        }
        for pane in &self.panes {
            let r = pane.content;
            sessions
                .get_mut(&pane.id)
                .unwrap()
                .resize(Size::from(PhysicalSize::new(r.width, r.height), self.cell));
        }
        if let Some(id) = self.capture.take()
            && let Some(session) = sessions.get_mut(&id)
        {
            session.pointer = Pointer::default();
        }
        self.update_title(sessions);
        self.window.request_redraw();
    }
    fn update_title(&self, sessions: &HashMap<Id, Session>) {
        let title = &sessions[&self.tabs.current().focus].title;
        self.window
            .set_title(if title.is_empty() { "Apus" } else { title });
    }
    fn draw(&mut self, sessions: &mut HashMap<Id, Session>, current: &Theme) {
        if self.gpu.as_ref().is_none_or(window::Gpu::lost) {
            if self.retry_after.is_some_and(|t| Instant::now() < t) {
                return;
            }
            // Drop the previous swapchain and drain its submission thread before
            // configuring a new surface for the same native window.
            self.gpu = None;
            match pollster::block_on(window::Gpu::new(self.window.clone())) {
                Ok(gpu) => {
                    self.size = gpu.size();
                    self.gpu = Some(gpu);
                    self.retry_after = None;
                    self.sync(sessions);
                }
                Err(error) => {
                    eprintln!("Apus GPU recovery failed: {error}");
                    self.retry_after = Some(Instant::now() + std::time::Duration::from_secs(1));
                    let window = Arc::downgrade(&self.window);
                    std::thread::spawn(move || {
                        std::thread::sleep(std::time::Duration::from_secs(1));
                        if let Some(window) = window.upgrade() {
                            window.request_redraw();
                        }
                    });
                    return;
                }
            }
        }
        let theme = self.command.as_ref().map_or(current, |c| &c.selected);
        let menu = self.command.as_ref().map(|cmd| (cmd, config::get()));
        let mut labels = Labels::build(
            &self.tabs,
            self.size.width,
            &self.panes,
            if self.tab_motion.drag.is_some() && matches!(self.hint, Some(Place::Bar(_))) {
                None
            } else {
                self.hint
            },
            theme,
            menu.as_ref()
                .map(|(cmd, cfg)| (*cmd, cmd.visible(&cfg.themes, self.size.height))),
            |id| {
                let t = &sessions[&id].title;
                if t.is_empty() {
                    format!("Shell {id}")
                } else {
                    t.clone()
                }
            },
        );
        if !self.error_dismissed && self.command.is_none() {
            labels.config_error(&config::get().errors);
        }
        labels.split_preview = self.split_preview;
        let bar = self.bar();
        if !self.tabs.hide_bar
            && self
                .tab_motion
                .draw(&self.tabs, &bar, self.hint, &mut labels, Instant::now())
        {
            self.window.request_redraw();
        }
        self.gpu
            .as_mut()
            .unwrap()
            .draw(&self.window, labels, &self.panes, sessions)
    }
    fn pointer(&mut self, mut event: WindowEvent, sessions: &mut HashMap<Id, Session>) {
        let p = match &event {
            WindowEvent::Touch(t) => t.location,
            _ => self.cursor,
        };
        let pane = if let Some(id) = self.capture {
            self.panes.iter().copied().find(|p| p.id == id)
        } else {
            self.pane(p).filter(|pane| p.y >= pane.body.y as f64)
        };
        let Some(pane) = pane else { return };
        let r = pane.content;
        let local = Point::new(p.x - r.x as f64, p.y - r.y as f64);
        let down = match &mut event {
            WindowEvent::CursorMoved { position, .. } => {
                *position = local;
                None
            }
            WindowEvent::Touch(t) => {
                t.location = local;
                match t.phase {
                    TouchPhase::Started => Some(true),
                    TouchPhase::Ended | TouchPhase::Cancelled => Some(false),
                    _ => None,
                }
            }
            WindowEvent::MouseInput { state, .. } => Some(state.is_pressed()),
            _ => None,
        };
        if let Some(pressed) = down {
            self.capture = pressed.then_some(pane.id);
            if pressed && self.tabs.current().focus != pane.id {
                self.tabs.focus(pane.id);
                self.update_title(sessions);
                self.window.request_redraw();
            }
        }
        let s = sessions.get_mut(&pane.id).unwrap();
        s.mods = self.mods;
        if matches!(
            event,
            WindowEvent::MouseInput { .. } | WindowEvent::MouseWheel { .. }
        ) {
            s.pointer.locate(local)
        }
        s.pointer_event(event);
    }
}
#[derive(Clone, Copy)]
struct Drag {
    source: WindowId,
    item: Item,
    start: Point,
    grab_x: f64,
    moved: bool,
    close_button: bool,
}
#[derive(Clone, Copy)]
enum Destination {
    Inside(WindowId, Place),
    Outside(Option<PhysicalPosition<i32>>),
    Cancel,
}
struct App {
    control: Option<tempfile::TempDir>,
    // X11 requires the clipboard owner to stay alive after copying.
    clipboard: Option<arboard::Clipboard>,
    events: Events,
    next: Id,
    frames: HashMap<WindowId, Frame>,
    sessions: HashMap<Id, Session>,
    drag: Option<Drag>,
    dnd: Option<wayland_drag::Dnd>,
    floating: Option<native_tabs::Floating>,
    order: Vec<WindowId>,
}
impl App {
    fn add(&mut self, frame: Frame) -> WindowId {
        let wid = frame.window.id();
        self.frames.insert(wid, frame);
        self.order.push(wid);
        wid
    }
    fn new_tab(&mut self, wid: WindowId) {
        if let Err(e) = self.open_shell(wid, Place::Bar(usize::MAX)) {
            if self.sessions.is_empty() {
                panic!("Cannot start terminal: {e}");
            }
            eprintln!("Cannot start tab: {e}");
        }
    }
    fn open_shell(&mut self, wid: WindowId, place: Place) -> std::io::Result<()> {
        let f = self.frames.get_mut(&wid).unwrap();
        let id = self.next;
        self.next += 1;
        let body = f.tabs.single_body(f.size.width, f.size.height);
        let size = Size::from(PhysicalSize::new(body.width, body.height), f.cell);
        let proxy = Proxy {
            id,
            replies: Arc::new(Replies {
                tx: OnceLock::new(),
                size: Mutex::new(size.pty()),
            }),
            events: self.events.clone(),
            wakeups: Default::default(),
        };
        let session = Session::new(
            f.window.clone(),
            proxy,
            size,
            id == 1,
            self.control.as_ref(),
        )?;
        self.sessions.insert(id, session);
        f.tabs.put(Tab::single(id), place);
        f.sync(&mut self.sessions);
        Ok(())
    }
    fn control(&mut self, id: Id, action: control::Action) -> std::io::Result<()> {
        self.cancel();
        let wid = self
            .sessions
            .get(&id)
            .ok_or_else(|| std::io::Error::other("pane closed"))?
            .window
            .id();
        match action {
            control::Action::Theme(theme) => self.set_theme(wid, theme),
            control::Action::Tab | control::Action::Split(_) => {
                let place = if let control::Action::Split(side) = action {
                    Place::Split(id, side)
                } else {
                    Place::Bar(usize::MAX)
                };
                self.open_shell(wid, place)
            }
        }
    }
    fn refresh(&mut self, el: &ActiveEventLoop, wid: WindowId) {
        let f = self.frames.get_mut(&wid).unwrap();
        if f.tabs.list.is_empty() {
            self.frames.remove(&wid);
            self.order.retain(|w| *w != wid);
            if self.frames.is_empty() {
                el.exit()
            }
        } else {
            f.sync(&mut self.sessions)
        }
    }
    fn close(&mut self, el: &ActiveEventLoop, item: Item) {
        self.cancel();
        let Some(s) = self.sessions.get(&item.id()) else {
            return;
        };
        let wid = s.window.id();
        let removed = self.frames.get_mut(&wid).unwrap().tabs.take(item);
        self.sessions.retain(|id, _| !removed.root.contains(*id));
        self.refresh(el, wid);
    }
    fn destination(&mut self, d: Drag, p: Point) -> Destination {
        let source = &self.frames[&d.source];
        let global = source
            .window
            .inner_position()
            .ok()
            .map(|o| PhysicalPosition::new(o.x + p.x as i32, o.y + p.y as i32));
        for &wid in self.order.iter().rev() {
            if self.floating.as_ref().is_some_and(|t| t.window == wid) {
                continue;
            }
            let f = &self.frames[&wid];
            let local = if wid == d.source {
                p
            } else if let (Some(g), Ok(o)) = (global, f.window.inner_position()) {
                Point::new((g.x - o.x) as f64, (g.y - o.y) as f64)
            } else {
                continue;
            };
            if local.x < 0.
                || local.y < 0.
                || local.x >= f.size.width as f64
                || local.y >= f.size.height as f64
            {
                continue;
            }
            self.restore(d);
            return self.local_destination(d, wid, local);
        }
        Destination::Outside(global.map(|p| {
            PhysicalPosition::new(
                p.x - d.grab_x.round() as i32,
                p.y - d.grab_y().round() as i32,
            )
        }))
    }
    fn local_destination(&self, d: Drag, wid: WindowId, local: Point) -> Destination {
        let source = &self.frames[&d.source];
        let f = &self.frames[&wid];
        if wid == d.source
            && f.tabs.on_bar(local.y)
            && let Item::Tab(id) = d.item
            && let Some(from) = f.tabs.index(id)
        {
            return Destination::Inside(wid, f.bar().reorder(from, local.x - d.grab_x));
        }
        let Some(place) = f.place(local) else {
            return Destination::Cancel;
        };
        if let Place::Split(id, _) = place
            && (id == d.item.id()
                || matches!(d.item, Item::Tab(_))
                    && source.tabs.index(id) == source.tabs.index(d.item.id()))
        {
            return Destination::Cancel;
        }
        Destination::Inside(wid, place)
    }
    fn preview(&mut self, dest: Destination) {
        let bounds = if let Destination::Inside(wid, place @ Place::Split(..)) = dest
            && let Some(d) = self.drag
        {
            let f = &self.frames[&wid];
            if f.hint == Some(place) {
                return;
            }
            f.tabs.preview_split(
                &self.frames[&d.source].tabs,
                d.item,
                place,
                f.size.width,
                f.size.height,
            )
        } else {
            None
        };
        for (&wid, f) in &mut self.frames {
            let hint = match dest {
                Destination::Inside(w, place) if w == wid => Some(place),
                _ => None,
            };
            if f.hint != hint {
                f.hint = hint;
                f.split_preview = hint.and(bounds);
                f.window.request_redraw()
            }
        }
    }
    fn cancel(&mut self) {
        if let Some(d) = self.drag.take() {
            self.restore(d);
            if let Some(f) = self.frames.get_mut(&d.source) {
                f.tab_motion.drag = None;
                f.window.set_cursor(CursorIcon::Default)
            }
            self.preview(Destination::Cancel);
        }
    }
    fn transfer(&mut self, el: &ActiveEventLoop, d: Drag, dest: Destination) {
        let (target, place) = match dest {
            Destination::Cancel => return,
            Destination::Inside(w, p) => (w, p),
            Destination::Outside(pos) => {
                let src = &self.frames[&d.source];
                let mut f = match Frame::create(el, pos, src.size, true) {
                    Ok(f) => f,
                    Err(e) => {
                        eprintln!("Cannot create window: {e}");
                        return;
                    }
                };
                f.cell = src.cell;
                (self.add(f), Place::Bar(0))
            }
        };
        let src = &mut self.frames.get_mut(&d.source).unwrap().tabs;
        if target == d.source {
            src.relocate(d.item, place)
        } else {
            let tab = src.take(d.item);
            self.frames.get_mut(&target).unwrap().tabs.put(tab, place);
            self.refresh(el, target);
            self.frames[&target].window.focus_window();
        }
        self.refresh(el, d.source);
    }
    fn press(&mut self, wid: WindowId) -> bool {
        let f = &self.frames[&wid];
        if f.capture.is_some() {
            return false;
        }
        let p = f.cursor;
        let grab_x;
        let item = if f.tabs.on_bar(p.y) {
            let bar = f.bar();
            let x = p.x as u32;
            if x >= bar.plus() * CELL_WIDTH {
                if x < (bar.plus() + 3) * CELL_WIDTH {
                    self.new_tab(wid)
                } else if bar
                    .shortcut(f.size.width, &config::active())
                    .is_some_and(|start| x / CELL_WIDTH >= start)
                {
                    let f = self.frames.get_mut(&wid).unwrap();
                    f.command = Some(Command::new((*config::active()).clone()));
                    f.window.request_redraw();
                }
                return true;
            }
            let Some((i, local)) = f.tab_motion.hit(&bar, x) else {
                return true;
            };
            grab_x = local as f64;
            Item::Tab(f.tabs.list[i].focus)
        } else if let Some(pane) = f.pane(p)
            && p.y < (pane.body.y as f64)
        {
            grab_x = (p.x - pane.body.x as f64).clamp(0., (22 * CELL_WIDTH) as f64);
            Item::Pane(pane.id)
        } else {
            return false;
        };
        self.drag = Some(Drag {
            source: wid,
            item,
            start: p,
            grab_x,
            moved: false,
            close_button: f.close_target(p).is_some(),
        });
        true
    }
    fn release(&mut self, el: &ActiveEventLoop) {
        let d = self.drag.unwrap();
        self.cancel();
        if d.close_button {
            let f = &self.frames[&d.source];
            if f.close_target(f.cursor) == Some(d.item.id()) {
                self.close(el, d.item);
            }
        } else if d.moved {
            let dest = self.destination(d, self.frames[&d.source].cursor);
            self.transfer(el, d, dest)
        } else {
            let f = self.frames.get_mut(&d.source).unwrap();
            f.tabs.focus(d.item.id());
            f.sync(&mut self.sessions);
        }
    }
    fn reload(&mut self, next: Arc<config::Config>) {
        let theme = next.reloaded_theme_with(&config::get(), &config::active(), command::saved);
        self.update_appearance(next, theme);
    }

    fn update_appearance(&mut self, next: Arc<config::Config>, theme: Theme) {
        let old = config::get();
        let current = config::active();
        let geometry = theme.cell != current.cell || next.show_tabs != old.show_tabs;
        if geometry {
            self.cancel();
        }
        config::install(next.clone());
        config::activate(theme);
        let active = config::active();
        for f in self.frames.values_mut() {
            if old.errors != next.errors {
                f.error_dismissed = false;
            }
            if let Some(cmd) = &mut f.command {
                cmd.selected = next.find(&cmd.selected.name).unwrap_or(&active).clone();
            }
            if active.font != current.font
                && let Some(gpu) = &mut f.gpu
            {
                gpu.reload_fonts();
            }
            if active.cell != current.cell {
                f.cell = active.cell;
                f.zoom_delta = 0.;
            }
            if geometry {
                f.tabs.hide_bar = !next.show_tabs;
                f.sync(&mut self.sessions);
            } else {
                f.window.request_redraw();
            }
        }
    }

    fn apply_theme(&mut self, wid: WindowId, theme: Theme) {
        if let Err(err) = self.set_theme(wid, theme) {
            eprintln!("Apus: {err}");
        }
    }
    fn set_theme(&mut self, wid: WindowId, theme: Theme) -> std::io::Result<()> {
        self.frames.get_mut(&wid).unwrap().command = None;
        self.update_appearance(config::get(), theme);
        command::save(&config::active()).map_err(|e| {
            std::io::Error::other(format!("theme applied but could not be saved: {e}"))
        })
    }

    fn key(&mut self, el: &ActiveEventLoop, wid: WindowId, event: KeyEvent) {
        let f = self.frames.get_mut(&wid).unwrap();
        let id = f.tabs.current().focus;
        if f.mods.control_key()
            && f.mods.shift_key()
            && event.physical_key == PhysicalKey::Code(KeyCode::KeyP)
        {
            if !event.repeat && self.drag.is_none() && f.capture.is_none() {
                f.command = f
                    .command
                    .is_none()
                    .then(|| Command::new((*config::active()).clone()));
                f.window.request_redraw();
            }
            return;
        }
        if let Some(cmd) = &mut f.command {
            f.window.request_redraw();
            match cmd.key(event.logical_key.as_ref()) {
                command::Action::Edit => {}
                command::Action::Cancel => f.command = None,
                command::Action::Apply(theme) => self.apply_theme(wid, theme),
            }
            return;
        }
        if !f.error_dismissed
            && self.drag.is_none()
            && event.logical_key == Key::Named(NamedKey::Escape)
            && !config::get().errors.is_empty()
        {
            f.error_dismissed = true;
            f.window.request_redraw();
            return;
        }
        if self.drag.is_some() && event.logical_key == Key::Named(NamedKey::Escape) {
            self.cancel();
            return;
        }
        if let Some(index) = keyboard::tab_index(event.physical_key, f.mods) {
            if !event.repeat && index < f.tabs.list.len() && index != f.tabs.active {
                f.tabs.active = index;
                f.sync(&mut self.sessions);
                self.cancel();
            }
            return;
        }
        if f.mods.control_key()
            && let PhysicalKey::Code(code) = event.physical_key
        {
            match code {
                KeyCode::Equal | KeyCode::NumpadAdd => return f.zoom(1, &mut self.sessions),
                KeyCode::Minus | KeyCode::NumpadSubtract => return f.zoom(-1, &mut self.sessions),
                KeyCode::Digit0 | KeyCode::Numpad0 => return f.zoom(0, &mut self.sessions),
                KeyCode::KeyC if f.mods.shift_key() => {
                    let text = self.sessions[&id].term.lock().selection_to_string();
                    if let Some(text) = text.filter(|s| !s.is_empty()) {
                        let result = match &mut self.clipboard {
                            Some(clipboard) => clipboard.set_text(text),
                            None => arboard::Clipboard::new().and_then(|mut clipboard| {
                                clipboard.set_text(text)?;
                                self.clipboard = Some(clipboard);
                                Ok(())
                            }),
                        };
                        if let Err(err) = result {
                            eprintln!("Apus: could not copy selection: {err}");
                        }
                    }
                    return;
                }
                KeyCode::KeyV if f.mods.shift_key() => {
                    let clipboard = match &mut self.clipboard {
                        Some(c) => Ok(c),
                        None => arboard::Clipboard::new().map(|c| self.clipboard.insert(c)),
                    };
                    match clipboard.and_then(|c| c.get_text()) {
                        Ok(text) if !text.is_empty() => {
                            let session = self.sessions.get_mut(&id).unwrap();
                            let bracketed = session
                                .term
                                .lock()
                                .mode()
                                .contains(TermMode::BRACKETED_PASTE);
                            session.motion.keyboard_input(true, Instant::now());
                            session.scroll(Scroll::Bottom);
                            session.write(keyboard::paste(&text, bracketed));
                        }
                        Err(err) => eprintln!("Apus: could not paste: {err}"),
                        _ => {}
                    }
                    return;
                }
                KeyCode::KeyT if f.mods.shift_key() => {
                    if !event.repeat {
                        self.cancel();
                        self.new_tab(wid)
                    }
                    return;
                }
                KeyCode::KeyW if f.mods.shift_key() => {
                    if !event.repeat {
                        self.close(el, Item::Pane(id))
                    }
                    return;
                }
                KeyCode::Tab => {
                    let n = f.tabs.list.len();
                    f.tabs.active =
                        (f.tabs.active + if f.mods.shift_key() { n - 1 } else { 1 }) % n;
                    f.sync(&mut self.sessions);
                    self.cancel();
                    return;
                }
                KeyCode::KeyM if f.mods.shift_key() && self.order.len() > 1 => {
                    let target = *self.order.iter().rev().find(|&&w| w != wid).unwrap();
                    let place = Place::Bar(self.frames[&target].tabs.list.len());
                    self.cancel();
                    self.transfer(
                        el,
                        Drag {
                            grab_x: 0.,
                            source: wid,
                            item: Item::Pane(id),
                            start: Default::default(),
                            moved: true,
                            close_button: false,
                        },
                        Destination::Inside(target, place),
                    );
                    return;
                }
                _ => {}
            }
        }
        let s = self.sessions.get_mut(&id).unwrap();
        s.mods = f.mods;
        s.keyboard(event)
    }
}
impl ApplicationHandler<UserEvent> for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.frames.is_empty() {
            let wid = self.add(Frame::new(el, None).unwrap());
            self.new_tab(wid)
        }
    }
    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.native_events(el)
    }
    fn user_event(&mut self, el: &ActiveEventLoop, event: UserEvent) {
        let (id, event) = match event {
            UserEvent::Reload(next) => return self.reload(next),
            UserEvent::Terminal(id, event) => (id, event),
            UserEvent::Control(req) => {
                let _ = req.reply.send(self.control(req.id, req.action));
                return;
            }
        };
        let Some(s) = self.sessions.get_mut(&id) else {
            return;
        };
        let f = &self.frames[&s.window.id()];
        match event {
            Event::Exit => self.close(el, Item::Pane(id)),
            Event::Wakeup => {
                if f.tabs.current().root.contains(id) {
                    f.window.request_redraw()
                }
            }
            Event::Title(_) | Event::ResetTitle => {
                s.title = if let Event::Title(t) = event {
                    t
                } else {
                    String::new()
                };
                f.update_title(&self.sessions);
                f.window.request_redraw()
            }
            Event::PtyWrite(t) => s.write(t),
            Event::TextAreaSizeRequest(cb) => s.write(cb(s.size.pty())),
            _ => {}
        }
    }
    fn window_event(&mut self, el: &ActiveEventLoop, wid: WindowId, event: WindowEvent) {
        let native = self.dragging_native();
        if native || self.floating.is_some() {
            match event {
                WindowEvent::CloseRequested
                    if self.floating.as_ref().is_some_and(|t| t.window == wid) =>
                {
                    self.cancel();
                    return;
                }
                WindowEvent::KeyboardInput { ref event, .. }
                    if event.logical_key == Key::Named(NamedKey::Escape) =>
                {
                    self.cancel();
                    return;
                }
                WindowEvent::MouseInput { .. } | WindowEvent::CursorMoved { .. } if native => {
                    return;
                }
                WindowEvent::KeyboardInput { .. }
                | WindowEvent::Touch(_)
                | WindowEvent::Ime(_)
                | WindowEvent::MouseWheel { .. } => return,
                WindowEvent::RedrawRequested | WindowEvent::Resized(_)
                    if self.floating.as_ref().is_some_and(|t| t.frozen)
                        && self.drag.is_some_and(|d| d.source == wid) =>
                {
                    return;
                }
                _ => {}
            }
        }
        let Some(f) = self.frames.get_mut(&wid) else {
            return;
        };
        match event {
            WindowEvent::CloseRequested => {
                self.cancel();
                self.sessions.retain(|_, s| s.window.id() != wid);
                self.frames.get_mut(&wid).unwrap().tabs.list.clear();
                self.refresh(el, wid);
            }
            WindowEvent::Resized(size) => {
                // Keep pane, PTY and scissor bounds in the same space as the surface.
                if let Some(gpu) = f.gpu.as_mut().filter(|g| !g.lost())
                    && let Some(size) = gpu.resize(size)
                {
                    f.size = size;
                    f.sync(&mut self.sessions);
                    if let Some(place @ Place::Split(..)) =
                        f.hint.take_if(|p| matches!(p, Place::Split(..)))
                    {
                        self.preview(Destination::Inside(wid, place));
                    }
                }
            }
            WindowEvent::RedrawRequested => f.draw(&mut self.sessions, &config::active()),
            WindowEvent::ModifiersChanged(m) => {
                f.mods = m.state();
                if !f.mods.control_key() {
                    f.zoom_delta = 0.;
                }
            }
            WindowEvent::KeyboardInput {
                event,
                is_synthetic: false,
                ..
            } if event.state.is_pressed() => self.key(el, wid, event),
            WindowEvent::Ime(Ime::Commit(t)) if f.command.is_some() => {
                f.command.as_mut().unwrap().insert(&t);
                f.window.request_redraw();
            }
            WindowEvent::Ime(Ime::Commit(t)) => {
                let s = self.sessions.get_mut(&f.tabs.current().focus).unwrap();
                s.motion.keyboard_input(true, Instant::now());
                s.scroll(Scroll::Bottom);
                s.write(t)
            }
            WindowEvent::Focused(true) => {
                self.order.retain(|w| *w != wid);
                self.order.push(wid);
            }
            WindowEvent::Focused(false) => {
                f.mods = Default::default();
                f.capture = None;
                for pane in &f.panes {
                    self.sessions.get_mut(&pane.id).unwrap().pointer = Default::default()
                }
                if self.drag.is_some_and(|d| d.source == wid) && !self.dragging_native() {
                    self.cancel()
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                f.cursor = position;
                if f.command.is_some() {
                    return;
                }
                if let Some(d) = &mut self.drag {
                    if d.source != wid || d.close_button {
                        return;
                    }
                    if !d.moved && (position.x - d.start.x).hypot(position.y - d.start.y) >= 5. {
                        d.moved = true;
                        f.window.set_cursor(CursorIcon::Grabbing);
                    }
                    let d = *d;
                    if d.moved {
                        let tear = position.x < 0.
                            || position.x >= f.size.width as f64
                            || position.y < 0.
                            || position.y >= f.size.height as f64;
                        if tear && self.dnd.as_mut().and_then(|n| n.start(&f.window)).is_some() {
                            f.tab_motion.drag = None;
                            self.preview(Destination::Outside(None));
                            return;
                        }
                        if let Item::Tab(id) = d.item {
                            f.tab_motion.drag = Some((id, position.x - d.grab_x));
                            f.window.request_redraw();
                        }
                        let dest = self.destination(d, position);
                        self.preview(dest);
                        if let Destination::Outside(Some(pos)) = dest {
                            self.detach(el, d, Some(pos));
                        }
                    }
                } else {
                    f.pointer(event, &mut self.sessions)
                }
            }
            WindowEvent::MouseInput { state, .. }
                if !f.error_dismissed
                    && f.command.is_none()
                    && self.drag.is_none()
                    && f.capture.is_none()
                    && f.cursor.y < (bar::ERROR_ROWS * CELL_HEIGHT) as f64
                    && !config::get().errors.is_empty() =>
            {
                if !state.is_pressed() {
                    f.error_dismissed = true;
                    f.window.request_redraw();
                }
            }
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } if f.command.is_some() && !state.is_pressed() => {
                let row = f.cursor.y as usize / CELL_HEIGHT as usize;
                let config = config::get();
                let themes = f
                    .command
                    .as_ref()
                    .unwrap()
                    .visible(&config.themes, f.size.height);
                if row > 0 && row <= themes.len() {
                    self.apply_theme(wid, themes[row - 1].clone());
                } else if row > themes.len() {
                    f.command = None;
                    f.window.request_redraw();
                }
            }
            WindowEvent::MouseInput { .. }
            | WindowEvent::Touch(_)
            | WindowEvent::MouseWheel { .. }
                if f.command.is_some() => {}
            WindowEvent::MouseInput {
                button: MouseButton::Left,
                state,
                ..
            } => {
                if state.is_pressed() {
                    if self.press(wid) {
                        return;
                    }
                } else if self.drag.is_some() {
                    self.release(el);
                    return;
                }
                self.frames
                    .get_mut(&wid)
                    .unwrap()
                    .pointer(event, &mut self.sessions)
            }
            WindowEvent::MouseWheel { delta, phase, .. }
                if self.drag.is_none() && f.mods.control_key() =>
            {
                let amount = match delta {
                    MouseScrollDelta::LineDelta(_, y) => y as f64,
                    MouseScrollDelta::PixelDelta(p) => p.y / 60.,
                };
                if !amount.is_finite() {
                    return;
                }
                if phase == TouchPhase::Started || f.zoom_delta * amount < 0. {
                    f.zoom_delta = 0.;
                }
                f.zoom_delta += amount;
                let steps = f.zoom_delta.trunc() as i32;
                f.zoom_delta = f.zoom_delta.fract();
                if steps != 0 {
                    f.zoom(steps, &mut self.sessions);
                }
            }
            WindowEvent::MouseInput { .. }
            | WindowEvent::MouseWheel { .. }
            | WindowEvent::Touch(_)
                if self.drag.is_none() =>
            {
                f.pointer(event, &mut self.sessions)
            }
            _ => {}
        }
    }
}
fn main() {
    if std::env::args_os().nth(1).as_deref() == Some(std::ffi::OsStr::new("--grapheme-span")) {
        if shell::print_span().is_err() {
            std::process::exit(1);
        }
        return;
    }
    match control::cli() {
        Ok(true) => return,
        Ok(false) => (),
        Err(e) => {
            eprintln!("apus: {e}");
            std::process::exit(1);
        }
    }
    let watcher = reload::init();
    config::activate(config::get().initial_theme_with(command::saved).clone());
    apus::prewarm_fonts();
    let mut builder = EventLoop::<UserEvent>::with_user_event();
    // winit prefers Wayland and falls back to X11 on X-only desktops.
    if std::env::var("APUS_BACKEND").as_deref() == Ok("x11") {
        use winit::platform::x11::EventLoopBuilderExtX11;
        builder.with_x11();
    }
    let el = builder.build().unwrap();
    let mut app = App {
        control: control::listen(el.create_proxy())
            .map_err(|e| eprintln!("Apus: control socket: {e}"))
            .ok(),
        clipboard: None,
        events: el.create_proxy(),
        next: 1,
        frames: Default::default(),
        sessions: Default::default(),
        drag: None,
        dnd: wayland_drag::Dnd::new(el.owned_display_handle()),
        floating: None,
        order: vec![],
    };
    if let Some(watcher) = watcher {
        watcher.start(el.create_proxy());
    }
    el.run_app(&mut app).unwrap()
}
