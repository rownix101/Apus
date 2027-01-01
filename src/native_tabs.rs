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
        // X11 moves an unmanaged preview explicitly. Wayland keeps the
        // attached toplevel as the final window after a successful drop.
        if let Some(float) = &self.floating {
            if let Some(pos) = pos {
                self.frames[&float.window].window.set_outer_position(pos)
            }
            return;
        }
        if pos.is_none() && !self.dnd.as_ref().is_some_and(wayland_drag::Dnd::can_attach) {
            return;
        }
        let src = &self.frames[&d.source];
        let mut frame = match Frame::create(el, pos, src.size, false) {
            Ok(f) => f,
            Err(err) => {
                eprintln!("Apus: {}: {err}", apus::config::messages().detach);
                return;
            }
        };
        frame.cell = src.cell;
        // Some compositors also pick the attached window as a DnD target.
        let _ = frame.window.set_cursor_hittest(false);
        let scale = src.window.scale_factor();
        let offset = (d.grab_x / scale).round() as i32;
        if pos.is_none()
            && self
                .dnd
                .as_mut()
                .unwrap()
                .attach(&frame.window, offset, (d.grab_y() / scale).round() as i32)
                .is_none()
        {
            return;
        }
        let src = self.frames.get_mut(&d.source).unwrap();
        let original = src.tabs.clone();
        let tab = src.tabs.take(d.item);
        let frozen = src.tabs.list.is_empty();
        if frozen {
            // Keep the drag origin mapped and its last buffer visible until drop.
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
                if float.frozen {
                    self.frames.get_mut(&d.source).unwrap().tabs.list.clear();
                }
                self.cancel();
                self.refresh(el, d.source);
                let window = &self.frames[&float.window].window;
                let _ = window.set_cursor_hittest(true);
                window.set_decorations(true);
                window.request_redraw();
                window.focus_window();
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
