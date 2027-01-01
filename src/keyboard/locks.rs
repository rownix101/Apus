// XKB's core Lock and Mod2 masks correspond to Caps Lock and Num Lock.
// Keep them distinct from Kitty's modifier bits.
use winit::raw_window_handle::{HasDisplayHandle, RawDisplayHandle};
use x11rb::{
    protocol::{
        xkb::{ConnectionExt, ID},
        xproto::ModMask,
    },
    rust_connection::RustConnection,
};

pub(super) const CAPS: u8 = 64;
pub(super) const NUM: u8 = 128;

pub struct X11Locks(RustConnection);

impl X11Locks {
    pub fn new(display: &impl HasDisplayHandle) -> Option<Self> {
        if !matches!(
            display.display_handle().ok()?.as_raw(),
            RawDisplayHandle::Xlib(_) | RawDisplayHandle::Xcb(_)
        ) {
            return None;
        }
        let (conn, _) = x11rb::connect(None).ok()?;
        let result = conn.xkb_use_extension(1, 0).ok()?.reply().ok()?.supported;
        result.then_some(Self(conn))
    }

    pub fn read(&self) -> Option<u32> {
        let state = self
            .0
            .xkb_get_state(ID::USE_CORE_KBD.into())
            .ok()?
            .reply()
            .ok()?;
        Some(state.locked_mods.into())
    }
}

pub(super) fn from_xkb(mask: u32) -> u8 {
    let caps = mask & u32::from(ModMask::LOCK) != 0;
    let num = mask & u32::from(ModMask::M2) != 0;
    (u8::from(caps) * CAPS) | (u8::from(num) * NUM)
}
