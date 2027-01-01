use super::*;
use std::time::Duration;
use winit::event_loop::ControlFlow;

// During a native drag sessions belong to a real, independently rendered
// window. Only the layout is copied, never the terminals or PTYs.
pub(super) struct Floating {
    pub window: WindowId,
    original: Tabs,
    pub frozen: bool,
}

impl Drag {
    pub(super) fn grab_y(self) -> f64 {
        if matches!(self.item, Item::Tab(_)) {
            self.start.y
        } else {
            CELL_HEIGHT as f64 / 2.
        }
    }
}
impl App {
    pub(super) fn finish_detach(&mut self, el: &ActiveEventLoop, d: Drag, float: Floating) {
        if float.frozen {
            self.frames.get_mut(&d.source).unwrap().tabs.list.clear();
        }
        self.cancel();
        self.refresh(el, d.source);
        let window = &self.frames[&float.window].window;
        let _ = window.set_cursor_hittest(true);
        window.request_redraw();
        window.focus_window();
    }

    // A successful drop removes the origin. Only cancellation leaves an
    // unmapped frame to recover once the drag has finished.
    pub(super) fn restore_hidden_origin(&mut self, el: &ActiveEventLoop) {
        let Some(id) = self.hidden_origin else { return };
        if self.drag.is_some_and(|d| {
            d.source == id && (self.dnd.is_some() || self.frames[&id].outgoing.is_some())
        }) {
            return;
        }
        let Some(src) = self.frames.get(&id) else {
            self.hidden_origin = None;
            return;
        };
        if self.dnd.is_none() && x11_opacity(&src.window, true).is_some() {
            self.hidden_origin = None;
            src.window.request_redraw();
            return;
        }
        // winit cannot remap a Wayland window after unmap. A fresh surface
        // gets a new configure handshake and frame callback.
        let replacement = match Frame::create(el, self.dnd.as_ref(), None, src.size, false) {
            Ok(frame) => frame,
            Err(err) => {
                eprintln!("Apus: {}: {err}", config::messages().window);
                el.set_control_flow(ControlFlow::WaitUntil(
                    Instant::now() + Duration::from_secs(1),
                ));
                return;
            }
        };
        self.hidden_origin = None;
        if src.window.is_maximized() {
            replacement.window.set_maximized(true);
        }
        let mut src = self.frames.remove(&id).unwrap();
        self.order.retain(|w| *w != id);
        src.gpu = None;
        src.window = replacement.window;
        src.sync(&mut self.sessions);
        self.add(src);
    }

    pub(super) fn dragging_native(&self) -> bool {
        self.dnd.as_ref().is_some_and(wayland_drag::Dnd::active)
    }
    pub(super) fn restore(&mut self, d: Drag) {
        let Some(snapshot) = self.floating.take() else {
            return;
        };
        self.frames.remove(&snapshot.window);
        self.order.retain(|id| *id != snapshot.window);
        let src = self.frames.get_mut(&d.source).unwrap();
        src.tabs = snapshot.original;
        src.sync(&mut self.sessions);
        // Renderer damage was consumed in the floating window.
        if let Some(gpu) = &mut src.gpu {
            gpu.invalidate_terminals()
        }
    }
    pub(super) fn detach(
        &mut self,
        el: &ActiveEventLoop,
        d: Drag,
        pos: Option<PhysicalPosition<i32>>,
    ) {
        // X11 moves the decorated preview explicitly. Wayland moves it
        // through the toplevel drag protocol.
        if let Some(float) = &self.floating {
            if let Some(pos) = pos {
                position_preview(&self.frames[&float.window].window, pos);
            }
            return;
        }
        if pos.is_none() && !self.dnd.as_ref().is_some_and(wayland_drag::Dnd::can_attach) {
            return;
        }
        let src = &self.frames[&d.source];
        let mut frame = match Frame::create(el, self.dnd.as_ref(), pos, src.size, false) {
            Ok(f) => f,
            Err(err) => {
                eprintln!("Apus: {}: {err}", apus::config::messages().detach);
                return;
            }
        };
        frame.cell = src.cell;
        // Some compositors also pick the attached window as a DnD target.
        let _ = frame.window.set_cursor_hittest(false);
        if let Some(pos) = pos {
            position_preview(&frame.window, pos);
        } else {
            // The Wayland offset is relative to the decorated geometry,
            // while the press coordinates start below the client-side title.
            let scale = src.window.scale_factor();
            let header = frame
                .window
                .outer_size()
                .height
                .saturating_sub(frame.window.inner_size().height);
            let x = (d.grab_x / scale).round() as i32;
            let y = ((d.grab_y() + f64::from(header)) / scale).round() as i32;
            if self
                .dnd
                .as_mut()
                .unwrap()
                .attach(&frame.window, x, y)
                .is_none()
            {
                return;
            }
        }
        let src = self.frames.get_mut(&d.source).unwrap();
        let original = src.tabs.clone();
        let tab = src.tabs.take(d.item);
        let frozen = src.tabs.list.is_empty();
        if frozen {
            // Keep the original layout available for cancellation.
            src.tabs = original.clone();
        } else {
            src.sync(&mut self.sessions);
        }
        frame.tabs.put(tab, Place::Bar(0));
        frame.sync(&mut self.sessions);
        let window = self.add(frame);
        self.floating = Some(Floating {
            window,
            original,
            frozen,
        });
    }
    pub(super) fn native_events(&mut self, el: &ActiveEventLoop) {
        let Some(dnd) = self.dnd.as_mut() else { return };
        let update = dnd.poll();
        // winit reads the shared socket, but DnD-only events don't wake its
        // application handler. Bound latency only while the grab is active.
        el.set_control_flow(if dnd.active() {
            ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(8))
        } else {
            ControlFlow::Wait
        });
        let (Some(update), Some(d)) = (update, self.drag) else {
            return;
        };
        if update.result == Some(false) {
            self.cancel();
            return;
        }
        let target = update.target.and_then(|(id, x, y)| {
            self.frames.iter().find_map(|(&wid, f)| {
                (wayland_drag::surface_id(&f.window).as_ref() == Some(&id)).then(|| {
                    let scale = f.window.scale_factor();
                    (wid, Point::new(x * scale, y * scale))
                })
            })
        });
        let mut dest = Destination::Outside(None);
        if let Some((wid, p)) = target
            && self.floating.as_ref().is_none_or(|t| t.window != wid)
        {
            self.restore(d);
            let f = self.frames.get_mut(&wid).unwrap();
            if wid == d.source
                && f.tabs.on_bar(p.y)
                && let Item::Tab(id) = d.item
            {
                let pos = Some((id, p.x - d.grab_x));
                if f.tab_motion.drag != pos {
                    f.tab_motion.drag = pos;
                    f.window.request_redraw();
                }
            }
            dest = self.local_destination(d, wid, p);
        }
        if update.result.is_some() {
            if matches!(dest, Destination::Outside(_))
                && let Some(float) = self.floating.take()
            {
                self.finish_detach(el, d, float);
            } else {
                self.cancel();
                self.transfer(el, d, dest);
            }
        } else {
            self.preview(dest);
            if matches!(dest, Destination::Outside(_)) {
                self.detach(el, d, None)
            }
        }
    }
}

fn position_preview(window: &Window, mut pos: PhysicalPosition<i32>) {
    if let (Ok(inner), Ok(outer)) = (window.inner_position(), window.outer_position()) {
        pos.x -= inner.x - outer.x;
        pos.y -= inner.y - outer.y;
    }
    window.set_outer_position(pos);
}

// Unmapping an X11 window releases its implicit pointer grab. Hide it
// through the compositor instead, keeping motion and release events alive.
pub(super) fn x11_opacity(window: &Window, visible: bool) -> Option<()> {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use x11rb::{
        connection::Connection,
        protocol::xproto::{AtomEnum, ConnectionExt, PropMode},
        wrapper::ConnectionExt as _,
    };
    let RawWindowHandle::Xlib(handle) = window.window_handle().ok()?.as_raw() else {
        return None;
    };
    let (conn, _) = x11rb::connect(None).ok()?;
    let atom = conn
        .intern_atom(false, b"_NET_WM_WINDOW_OPACITY")
        .ok()?
        .reply()
        .ok()?
        .atom;
    let id = handle.window as u32;
    if visible {
        conn.delete_property(id, atom).ok()?.check().ok()?;
    } else {
        conn.change_property32(PropMode::REPLACE, id, atom, AtomEnum::CARDINAL, &[0])
            .ok()?
            .check()
            .ok()?;
    }
    conn.flush().ok()
}
