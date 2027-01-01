//! Native tab DnD on winit's display. The compositor supplies surface-local
//! coordinates and moves the attached toplevel, including across outputs.
use wayland_client::{
    Connection, Dispatch, EventQueue, Proxy, QueueHandle, WEnum,
    backend::{Backend, ObjectId},
    globals::{GlobalListContents, registry_queue_init},
    protocol::wl_registry,
    protocol::{
        wl_data_device as device, wl_data_device_manager as manager, wl_data_offer as offer,
        wl_data_source as source, wl_keyboard, wl_pointer, wl_seat, wl_surface,
    },
};
use wayland_protocols::xdg::{
    shell::client::xdg_toplevel::XdgToplevel,
    toplevel_drag::v1::client::{
        xdg_toplevel_drag_manager_v1::XdgToplevelDragManagerV1 as Manager,
        xdg_toplevel_drag_v1::XdgToplevelDragV1 as Attached,
    },
};
use winit::{
    event_loop::OwnedDisplayHandle,
    platform::wayland::WindowExtWayland,
    raw_window_handle::{HasDisplayHandle, HasWindowHandle, RawDisplayHandle, RawWindowHandle},
    window::Window,
};

const MIME: &str = "application/x-apus-internal-tab";
type Surface = wl_surface::WlSurface;

pub fn surface_id(window: &Window) -> Option<ObjectId> {
    let RawWindowHandle::Wayland(h) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    // SAFETY: winit owns this wl_surface for the lifetime of the borrowed Window.
    unsafe { ObjectId::from_ptr(Surface::interface(), h.surface.as_ptr().cast()).ok() }
}

#[derive(Default)]
pub(crate) struct State {
    keyboard: Option<wl_keyboard::WlKeyboard>,
    keyboard_focus: Option<ObjectId>,
    focus_locks: Option<u32>,
    pointer: Option<wl_pointer::WlPointer>,
    focus: Option<ObjectId>,
    press: Option<(ObjectId, u32)>,
    incoming: Option<offer::WlDataOffer>,
    offer: Option<offer::WlDataOffer>,
    source: Option<source::WlDataSource>,
    target: Option<(ObjectId, f64, f64)>,
    result: Option<bool>,
}
pub struct Dnd {
    pub layers: Option<crate::window::wayland::Globals>,
    conn: Connection,
    queue: EventQueue<State>,
    state: State,
    manager: manager::WlDataDeviceManager,
    device: device::WlDataDevice,
    extension: Option<Manager>,
    drag: Option<Attached>,
    _display: OwnedDisplayHandle,
}

pub struct Update {
    pub target: Option<(ObjectId, f64, f64)>,
    pub result: Option<bool>,
}

impl Dnd {
    pub fn new(display: OwnedDisplayHandle) -> Option<Self> {
        let RawDisplayHandle::Wayland(h) = display.display_handle().ok()?.as_raw() else {
            return None;
        };
        // SAFETY: _display keeps winit's connection alive until the guest backend is dropped.
        let backend = unsafe { Backend::from_foreign_display(h.display.as_ptr().cast()) };
        let conn = Connection::from_backend(backend);
        let (globals, mut queue) = registry_queue_init::<State>(&conn).ok()?;
        let qh = queue.handle();
        let layers = crate::window::wayland::Globals::bind(&conn, &globals, &qh);
        let seat: wl_seat::WlSeat = globals.bind(&qh, 1..=8, ()).ok()?;
        let manager: manager::WlDataDeviceManager = globals.bind(&qh, 3..=3, ()).ok()?;
        let extension = globals.bind(&qh, 1..=1, ()).ok();
        let device = manager.get_data_device(&seat, &qh, ());
        let mut state = State::default();
        queue.roundtrip(&mut state).ok()?;
        Some(Self {
            layers,
            conn,
            queue,
            state,
            manager,
            device,
            extension,
            drag: None,
            _display: display,
        })
    }
    // Use the same seat and guest queue as the pointer. winit 0.30 does not
    // expose locked modifiers, but dispatches the shared display before input.
    pub fn focus_locks(&mut self, window: &Window) -> Option<u32> {
        self.queue.dispatch_pending(&mut self.state).ok()?;
        if self.state.keyboard_focus.as_ref()? != &surface_id(window)? {
            return None;
        }
        self.state.focus_locks
    }
    pub fn active(&self) -> bool {
        self.state.source.is_some()
    }
    pub fn start(&mut self, window: &Window) -> Option<()> {
        self.queue.dispatch_pending(&mut self.state).ok()?;
        let (id, serial) = self.state.press.take()?;
        if self.active() || id != surface_id(window)? {
            return None;
        }
        let surface = Surface::from_id(&self.conn, id).ok()?;
        let qh = self.queue.handle();
        let src = self.manager.create_data_source(&qh, ());
        src.offer(MIME.into());
        src.set_actions(manager::DndAction::Move);
        self.drag = self
            .extension
            .as_ref()
            .map(|m| m.get_xdg_toplevel_drag(&src, &qh, ()));
        self.device.start_drag(Some(&src), &surface, None, serial);
        self.state.source = Some(src);
        self.state.target = None;
        // Resolve the initial enter before allocating a preview. A single
        // motion can cross directly into another Apus window.
        let _ = self.queue.roundtrip(&mut self.state);
        Some(())
    }
    pub fn unmap(&self, window: &Window) -> bool {
        let Some(surface) = surface_id(window).and_then(|id| Surface::from_id(&self.conn, id).ok())
        else {
            return false;
        };
        surface.attach(None, 0, 0);
        surface.commit();
        true
    }
    pub fn can_attach(&self) -> bool {
        self.drag.is_some()
    }
    pub fn attach(&mut self, window: &Window, x: i32, y: i32) -> Option<()> {
        // Creating a winit window can dispatch the display while the user
        // releases the button. Never attach after the drag has ended.
        self.queue.dispatch_pending(&mut self.state).ok()?;
        if self.state.result.is_some() {
            return None;
        }
        let ptr = window.xdg_toplevel()?;
        // SAFETY: this xdg_toplevel belongs to the live winit window on our display.
        let id = unsafe { ObjectId::from_ptr(XdgToplevel::interface(), ptr.as_ptr().cast()).ok()? };
        let top = XdgToplevel::from_id(&self.conn, id).ok()?;
        self.drag.as_ref()?.attach(&top, x, y);
        Some(())
    }
    pub fn poll(&mut self) -> Option<Update> {
        self.queue.dispatch_pending(&mut self.state).ok()?;
        let s = &mut self.state;
        s.source.as_ref()?;
        let result = s.result.take();
        if result.is_some() {
            if let Some(drag) = self.drag.take() {
                drag.destroy()
            }
            s.source.take().unwrap().destroy();
            if let Some(o) = s.offer.take() {
                o.destroy()
            }
        }
        Some(Update {
            target: s.target.clone(),
            result,
        })
    }
}

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for State {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}
wayland_client::delegate_noop!(State: ignore manager::WlDataDeviceManager);
wayland_client::delegate_noop!(State: ignore Manager);
wayland_client::delegate_noop!(State: ignore Attached);
wayland_client::delegate_noop!(State: ignore offer::WlDataOffer);

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(
        s: &mut Self,
        seat: &wl_seat::WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities {
            capabilities: WEnum::Value(c),
        } = event
        {
            if c.contains(wl_seat::Capability::Keyboard) {
                s.keyboard.get_or_insert_with(|| seat.get_keyboard(qh, ()));
            } else if let Some(k) = s.keyboard.take() {
                if k.version() >= 3 {
                    k.release();
                }
                s.keyboard_focus = None;
                s.focus_locks = None;
            }
            if c.contains(wl_seat::Capability::Pointer) {
                s.pointer.get_or_insert_with(|| seat.get_pointer(qh, ()));
            } else if let Some(p) = s.pointer.take() {
                if p.version() >= 3 {
                    p.release()
                }
                s.press = None;
            }
        }
    }
}
impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(
        s: &mut Self,
        keyboard: &wl_keyboard::WlKeyboard,
        event: wl_keyboard::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if s.keyboard.as_ref() != Some(keyboard) {
            return;
        }
        match event {
            wl_keyboard::Event::Enter { surface, .. } => {
                s.keyboard_focus = Some(surface.id());
                s.focus_locks = None;
            }
            // The first modifiers event after enter is the focus snapshot.
            // Later events may already include lock keys queued for winit.
            wl_keyboard::Event::Modifiers { mods_locked, .. } if s.keyboard_focus.is_some() => {
                s.focus_locks.get_or_insert(mods_locked);
            }
            wl_keyboard::Event::Leave { .. } => {
                s.keyboard_focus = None;
                s.focus_locks = None;
            }
            _ => {}
        }
    }
}
impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(
        s: &mut Self,
        _: &wl_pointer::WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Enter { surface, .. } => s.focus = Some(surface.id()),
            wl_pointer::Event::Leave { .. } => s.focus = None,
            wl_pointer::Event::Button {
                serial,
                button: 0x110,
                state,
                ..
            } => {
                s.press = match state {
                    WEnum::Value(wl_pointer::ButtonState::Pressed) => {
                        s.focus.clone().map(|id| (id, serial))
                    }
                    _ => None,
                };
            }
            _ => {}
        }
    }
}
impl Dispatch<source::WlDataSource, ()> for State {
    fn event(
        s: &mut Self,
        src: &source::WlDataSource,
        event: source::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if s.source.as_ref() != Some(src) {
            return;
        }
        match event {
            source::Event::DndDropPerformed => s.result = Some(true),
            // Mutter can send both drop_performed and cancelled for a
            // successful tear-off onto empty desktop space.
            source::Event::Cancelled => {
                s.result.get_or_insert(false);
            }
            _ => {} // No terminal data leaves the process. Dropping Send closes its fd.
        }
    }
}
impl Dispatch<device::WlDataDevice, ()> for State {
    wayland_client::event_created_child!(State, device::WlDataDevice, [
        device::EVT_DATA_OFFER_OPCODE => (offer::WlDataOffer, ())
    ]);
    fn event(
        s: &mut Self,
        _: &device::WlDataDevice,
        event: device::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            device::Event::DataOffer { id } => s.incoming = Some(id),
            device::Event::Selection { .. } => {
                if let Some(o) = s.incoming.take() {
                    o.destroy()
                }
            }
            device::Event::Enter {
                serial,
                surface,
                x,
                y,
                id,
            } => {
                s.offer = s.incoming.take();
                if let Some(o) = id
                    && s.source.is_some()
                {
                    o.accept(serial, Some(MIME.into()));
                    o.set_actions(manager::DndAction::Move, manager::DndAction::Move);
                    s.target = Some((surface.id(), x, y));
                }
            }
            device::Event::Motion { x, y, .. } => {
                if let Some((_, px, py)) = &mut s.target {
                    *px = x;
                    *py = y
                }
            }
            device::Event::Leave => {
                if let Some(o) = s.offer.take() {
                    o.destroy()
                }
                if s.result.is_none() {
                    s.target = None
                }
            }
            device::Event::Drop => {
                if let Some(o) = s.offer.take() {
                    if s.source.is_some() {
                        o.finish();
                        s.result = Some(true)
                    }
                    o.destroy();
                }
            }
            _ => {}
        }
    }
}
