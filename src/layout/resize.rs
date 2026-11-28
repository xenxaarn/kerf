//! Interactive resize transaction anchored to the validated initial grab.
use smithay::{
    desktop::Window,
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
    utils::{Logical, Point, Rectangle, Serial},
};
#[derive(Clone)]
pub struct Resize {
    pub window: Window,
    pub origin: Point<f64, Logical>,
    pub geometry: Rectangle<i32, Logical>,
    pub edges: ResizeEdge,
    pub active: bool,
    pub final_serial: Option<Serial>,
    pub final_acked: bool,
}
pub fn left(edge: ResizeEdge) -> bool {
    matches!(
        edge,
        ResizeEdge::Left | ResizeEdge::TopLeft | ResizeEdge::BottomLeft
    )
}
pub fn top(edge: ResizeEdge) -> bool {
    matches!(
        edge,
        ResizeEdge::Top | ResizeEdge::TopLeft | ResizeEdge::TopRight
    )
}
use crate::state::CompositorState;
use smithay::{
    reexports::wayland_protocols::xdg::shell::server::xdg_toplevel,
    wayland::{compositor::with_states, shell::xdg::SurfaceCachedState},
};
impl CompositorState {
    pub fn begin_resize(&mut self, window: Window, origin: Point<f64, Logical>, edges: ResizeEdge) {
        if self.session_lock.is_locked() {
            return;
        }
        if edges == ResizeEdge::None || self.saved_geometry.iter().any(|(w, _)| w == &window) {
            return;
        }
        let Some(loc) = self.space.element_location(&window) else {
            return;
        };
        self.resizing = Some(Resize {
            geometry: Rectangle::new(loc, window.geometry().size),
            window,
            origin,
            edges,
            active: true,
            final_serial: None,
            final_acked: false,
        });
        self.update_resize();
    }
    pub fn update_resize(&mut self) {
        let Some(resize) = self.resizing.as_ref().filter(|r| r.active) else {
            return;
        };
        let delta = self.pointer_location - resize.origin;
        let mut size = resize.geometry.size;
        if left(resize.edges) {
            size.w = size.w.saturating_sub(delta.x.round() as i32);
        } else if matches!(
            resize.edges,
            ResizeEdge::Right | ResizeEdge::TopRight | ResizeEdge::BottomRight
        ) {
            size.w = size.w.saturating_add(delta.x.round() as i32);
        }
        if top(resize.edges) {
            size.h = size.h.saturating_sub(delta.y.round() as i32);
        } else if matches!(
            resize.edges,
            ResizeEdge::Bottom | ResizeEdge::BottomLeft | ResizeEdge::BottomRight
        ) {
            size.h = size.h.saturating_add(delta.y.round() as i32);
        }
        #[cfg(feature = "xwayland")]
        if let Some(x11) = resize.window.x11_surface() {
            let min = x11.min_size().unwrap_or_else(|| (1, 1).into());
            let max = x11.max_size().unwrap_or_else(|| (16384, 16384).into());
            size.w = size.w.clamp(
                min.w.clamp(1, 16384),
                max.w.clamp(min.w.clamp(1, 16384), 16384),
            );
            size.h = size.h.clamp(
                min.h.clamp(1, 16384),
                max.h.clamp(min.h.clamp(1, 16384), 16384),
            );
            let mut loc = resize.geometry.loc;
            if left(resize.edges) {
                loc.x += resize.geometry.size.w - size.w;
            }
            if top(resize.edges) {
                loc.y += resize.geometry.size.h - size.h;
            }
            if let Err(error) = x11.configure(Rectangle::new(loc, size)) {
                tracing::warn!(%error,"X11 resize failed");
            }
            return;
        }
        let Some(surface) = resize.window.toplevel() else {
            return;
        };
        let (min, max) = with_states(surface.wl_surface(), |states| {
            let mut cached = states.cached_state.get::<SurfaceCachedState>();
            let current = cached.current();
            (current.min_size, current.max_size)
        });
        size.w = size.w.max(min.w.max(1));
        size.h = size.h.max(min.h.max(1));
        if max.w > 0 {
            size.w = size.w.min(max.w.max(min.w.max(1)));
        }
        if max.h > 0 {
            size.h = size.h.min(max.h.max(min.h.max(1)));
        }
        surface.with_pending_state(|s| {
            s.size = Some(size);
            s.states.set(xdg_toplevel::State::Resizing);
        });
        surface.send_pending_configure();
    }
    pub fn finish_resize(&mut self) {
        #[cfg(feature = "xwayland")]
        if self
            .resizing
            .as_ref()
            .is_some_and(|resize| resize.window.x11_surface().is_some())
        {
            self.resizing = None;
            return;
        }
        if let Some(resize) = self.resizing.as_mut().filter(|r| r.active) {
            resize.active = false;
            if let Some(surface) = resize.window.toplevel() {
                surface.with_pending_state(|s| {
                    s.states.unset(xdg_toplevel::State::Resizing);
                });
                resize.final_serial = Some(surface.send_configure());
            }
        }
    }
    pub fn resize_committed(&mut self, window: &Window) {
        let Some(resize) = self.resizing.as_ref().filter(|r| &r.window == window) else {
            return;
        };
        let mut loc = resize.geometry.loc;
        if left(resize.edges) {
            loc.x += resize.geometry.size.w - window.geometry().size.w;
        }
        if top(resize.edges) {
            loc.y += resize.geometry.size.h - window.geometry().size.h;
        }
        self.space.map_element(window.clone(), loc, false);
        if resize.final_acked {
            self.resizing = None;
        }
    }
}
