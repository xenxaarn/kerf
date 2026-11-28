//! Floating placement, keyboard focus and compositor-owned move policy.
use crate::state::CompositorState;
use smithay::wayland::seat::WaylandFocus;
use smithay::{
    desktop::{Window, WindowSurfaceType},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Point, SERIAL_COUNTER},
};

pub fn initial_location(index: usize) -> Point<i32, Logical> {
    configured_location(index, &crate::config::Placement::default())
}

pub fn configured_location(
    index: usize,
    placement: &crate::config::Placement,
) -> Point<i32, Logical> {
    // Runtime config is validated; saturating arithmetic also keeps this helper
    // safe for direct library callers with unchecked values.
    let slot = (index % placement.wrap_after.clamp(1, 128)) as i32;
    let offset = slot.saturating_mul(placement.step);
    (
        placement.origin[0].saturating_add(offset),
        placement.origin[1].saturating_add(offset),
    )
        .into()
}
impl CompositorState {
    pub fn focus_window(&mut self, window: Option<Window>) {
        if self.session_lock.is_locked() {
            if let Some(keyboard) = self.seat.get_keyboard() {
                keyboard.set_focus(self, self.lock_focus(), SERIAL_COUNTER.next_serial());
            }
            return;
        }
        let exclusive = self.exclusive_layer();
        let window = if exclusive.is_some() { None } else { window };
        if let Some(window) = &window {
            self.space.raise_element(window, true);
        }
        for candidate in self.space.elements() {
            candidate.set_activated(window.as_ref() == Some(candidate));
            if let Some(top) = candidate.toplevel() {
                top.send_pending_configure();
            }
        }
        let focus = exclusive.map(Into::into).or_else(|| {
            window.and_then(|window| {
                let surface = window.wl_surface()?.into_owned();
                Some(crate::protocols::keyboard_focus::KeyboardFocus {
                    surface,
                    #[cfg(feature = "xwayland")]
                    x11: window.x11_surface().cloned(),
                })
            })
        });
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, focus, SERIAL_COUNTER.next_serial());
        }
    }
    pub fn focused_window(&self) -> Option<Window> {
        let mut focus = self.seat.get_keyboard()?.current_focus()?.surface;
        if let Some(popup) = self.popups.find_popup(&focus) {
            if let Ok(root) = smithay::desktop::find_popup_root_surface(&popup) {
                focus = root;
            }
        }
        self.space
            .elements()
            .find(|w| w.wl_surface().is_some_and(|surface| *surface == focus))
            .cloned()
    }
    pub fn surface_under_pointer(&self) -> Option<(WlSurface, Point<f64, Logical>)> {
        if self.session_lock.is_locked() {
            return self
                .lock_focus()
                .map(|focus| (focus.surface, (0.0, 0.0).into()));
        }
        if let Some((surface, location, _)) = self.layer_under_pointer(true) {
            return Some((surface, location));
        }
        let Some((window, location)) = self.space.element_under(self.pointer_location) else {
            return self
                .layer_under_pointer(false)
                .map(|(surface, location, _)| (surface, location));
        };
        let (surface, offset) = window.surface_under(
            self.pointer_location - location.to_f64(),
            WindowSurfaceType::ALL,
        )?;
        Some((surface, (location + offset).to_f64()))
    }
    pub fn begin_move(&mut self, window: Window) {
        self.begin_move_at(window, self.pointer_location);
    }
    pub fn begin_move_at(&mut self, window: Window, grab_origin: Point<f64, Logical>) {
        if self.session_lock.is_locked() {
            return;
        }
        if self.saved_geometry.iter().any(|(w, _)| w == &window) {
            return;
        }
        if let Some(location) = self.space.element_location(&window) {
            // A client may wait for a drag threshold before requesting a move.
            // Preserve displacement since the validated button press, not merely
            // motion occurring after we receive the asynchronous xdg request.
            let offset = grab_origin - location.to_f64();
            self.space.map_element(
                window.clone(),
                (self.pointer_location - offset).to_i32_round(),
                false,
            );
            self.moving = Some((window, offset));
        }
    }
    pub fn spawn_terminal(&mut self) {
        for argv in &self.config.terminals {
            let Some(binary) = argv.first() else {
                continue;
            };
            let mut command = std::process::Command::new(binary);
            command
                .args(&argv[1..])
                .env("WAYLAND_DISPLAY", &self.socket_name);
            #[cfg(feature = "xwayland")]
            if self.config.xwayland {
                if let Some(display) = self.xwayland.display {
                    command.env("DISPLAY", format!(":{display}"));
                } else {
                    command.env_remove("DISPLAY");
                }
            }
            match command.spawn() {
                Ok(child) => {
                    self.children.push(child);
                    return;
                }
                Err(error) if error.kind() == std::io::ErrorKind::NotFound => continue,
                Err(error) => tracing::warn!(binary, %error, "terminal launch failed"),
            }
        }
        tracing::warn!("No usable terminal found; check configured terminal executables and PATH");
    }
    pub fn reap_children(&mut self) {
        self.children.retain_mut(|child| match child.try_wait() {
            Ok(Some(_)) => false,
            Ok(None) => true,
            Err(error) => {
                tracing::warn!(%error, "cannot reap terminal");
                false
            }
        });
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn configured_placement_wraps() {
        let placement = crate::config::Placement {
            origin: [10, 20],
            step: 7,
            wrap_after: 3,
        };
        assert_eq!(configured_location(2, &placement), (24, 34).into());
        assert_eq!(configured_location(3, &placement), (10, 20).into());
    }
    #[test]
    fn placement_is_bounded_and_staggered() {
        assert_ne!(initial_location(0), initial_location(1));
        assert_eq!(initial_location(0), initial_location(12));
    }
}

pub mod policy;

pub mod resize;
