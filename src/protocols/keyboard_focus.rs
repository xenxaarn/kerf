//! Preserve the X11 keyboard target while exposing its associated Wayland surface.
use crate::state::CompositorState;
use smithay::{
    backend::input::KeyState,
    input::{
        keyboard::{KeyboardTarget, KeysymHandle, ModifiersState},
        Seat,
    },
    reexports::wayland_server::{protocol::wl_surface::WlSurface, Resource},
    utils::{IsAlive, Serial},
    wayland::seat::WaylandFocus,
};
#[derive(Debug, Clone)]
pub struct KeyboardFocus {
    pub surface: WlSurface,
    #[cfg(feature = "xwayland")]
    pub x11: Option<smithay::xwayland::X11Surface>,
}
impl PartialEq for KeyboardFocus {
    fn eq(&self, other: &Self) -> bool {
        self.surface == other.surface
    }
}
impl From<WlSurface> for KeyboardFocus {
    fn from(surface: WlSurface) -> Self {
        Self {
            surface,
            #[cfg(feature = "xwayland")]
            x11: None,
        }
    }
}
impl IsAlive for KeyboardFocus {
    fn alive(&self) -> bool {
        self.surface.is_alive()
    }
}
impl WaylandFocus for KeyboardFocus {
    fn wl_surface(&self) -> Option<std::borrow::Cow<'_, WlSurface>> {
        Some(std::borrow::Cow::Borrowed(&self.surface))
    }
}
impl KeyboardTarget<CompositorState> for KeyboardFocus {
    fn enter(
        &self,
        seat: &Seat<CompositorState>,
        data: &mut CompositorState,
        keys: Vec<KeysymHandle<'_>>,
        serial: Serial,
    ) {
        #[cfg(feature = "xwayland")]
        if let Some(window) = &self.x11 {
            return window.enter(seat, data, keys, serial);
        }
        KeyboardTarget::enter(&self.surface, seat, data, keys, serial);
    }
    fn leave(&self, seat: &Seat<CompositorState>, data: &mut CompositorState, serial: Serial) {
        #[cfg(feature = "xwayland")]
        if let Some(window) = &self.x11 {
            return window.leave(seat, data, serial);
        }
        KeyboardTarget::leave(&self.surface, seat, data, serial);
    }
    fn key(
        &self,
        seat: &Seat<CompositorState>,
        data: &mut CompositorState,
        key: KeysymHandle<'_>,
        state: KeyState,
        serial: Serial,
        time: u32,
    ) {
        #[cfg(feature = "xwayland")]
        if let Some(window) = &self.x11 {
            return window.key(seat, data, key, state, serial, time);
        }
        self.surface.key(seat, data, key, state, serial, time);
    }
    fn modifiers(
        &self,
        seat: &Seat<CompositorState>,
        data: &mut CompositorState,
        mods: ModifiersState,
        serial: Serial,
    ) {
        #[cfg(feature = "xwayland")]
        if let Some(window) = &self.x11 {
            return window.modifiers(seat, data, mods, serial);
        }
        self.surface.modifiers(seat, data, mods, serial);
    }
}
impl From<KeyboardFocus> for WlSurface {
    fn from(focus: KeyboardFocus) -> Self {
        focus.surface
    }
}
impl From<smithay::desktop::PopupKind> for KeyboardFocus {
    fn from(popup: smithay::desktop::PopupKind) -> Self {
        WlSurface::from(popup).into()
    }
}
