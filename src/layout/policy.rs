//! Workspace, focus and startup-config reload policy.
use crate::{bindings::Action, state::CompositorState};
use smithay::wayland::seat::WaylandFocus;
use smithay::{
    desktop::{PopupManager, Window},
    reexports::{
        wayland_protocols::xdg::shell::server::xdg_toplevel,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    utils::{Logical, Point, Rectangle},
};
impl CompositorState {
    pub fn window_for_surface(&self, surface: &WlSurface) -> Option<Window> {
        self.space
            .elements()
            .chain(self.parked.iter().flatten().map(|(w, _)| w))
            .find(|w| w.wl_surface().is_some_and(|s| &*s == surface))
            .cloned()
    }
    pub fn forget_window(&mut self, window: &Window) {
        let focused = self.focused_window().as_ref() == Some(window);
        self.space.unmap_elem(window);
        for workspace in &mut self.parked {
            workspace.retain(|(w, _)| w != window);
        }
        self.saved_geometry.retain(|(w, _)| w != window);
        if self.resizing.as_ref().is_some_and(|r| &r.window == window) {
            self.resizing = None;
        }
        if self.moving.as_ref().is_some_and(|(w, _)| w == window) {
            self.moving = None;
        }
        if focused {
            self.restore_focus();
        }
    }
    pub fn restore_focus(&mut self) {
        let next = self.space.elements().next_back().cloned();
        self.focus_window(next);
    }
    pub fn dismiss_popups(&mut self) {
        for window in self.space.elements() {
            if let Some(top) = window.toplevel() {
                let popups: Vec<_> = PopupManager::popups_for_surface(top.wl_surface()).collect();
                for (popup, _) in popups {
                    let _ = PopupManager::dismiss_popup(top.wl_surface(), &popup);
                }
            }
        }
        self.popups.cleanup();
    }
    pub fn switch_workspace(&mut self, number: u8) {
        if self.session_lock.is_locked() {
            return;
        }
        if !(1..=9).contains(&number) || self.active_workspace == usize::from(number - 1) {
            return;
        }
        if self.seat.get_pointer().is_some_and(|p| p.is_grabbed()) {
            return;
        }
        self.dismiss_popups();
        self.focus_window(None);
        let current: Vec<_> = self
            .space
            .elements()
            .filter_map(|w| self.space.element_location(w).map(|loc| (w.clone(), loc)))
            .collect();
        for (window, _) in &current {
            self.space.unmap_elem(window);
        }
        self.parked[self.active_workspace] = current;
        self.active_workspace = usize::from(number - 1);
        for (window, location) in std::mem::take(&mut self.parked[self.active_workspace]) {
            self.space.map_element(window, location, false);
        }
        self.reflow_expanded();
        self.restore_focus();
        tracing::info!(workspace = number, "workspace switched");
    }
    pub fn send_to_workspace(&mut self, number: u8) {
        if self.session_lock.is_locked() {
            return;
        }
        if !(1..=9).contains(&number) || self.active_workspace == usize::from(number - 1) {
            return;
        }
        if self.seat.get_pointer().is_some_and(|p| p.is_grabbed()) {
            return;
        }
        if let Some(window) = self.focused_window() {
            if let Some(location) = self.space.element_location(&window) {
                self.dismiss_popups();
                self.space.unmap_elem(&window);
                window.set_activated(false);
                if let Some(top) = window.toplevel() {
                    top.send_pending_configure();
                }
                self.parked[usize::from(number - 1)].push((window, location));
                self.restore_focus();
            }
        }
    }
    pub fn output_area(&self, fullscreen: bool) -> Option<Rectangle<i32, Logical>> {
        let output = self.space.outputs().next()?;
        if fullscreen {
            self.space.output_geometry(output)
        } else {
            let mut area = smithay::desktop::layer_map_for_output(output).non_exclusive_zone();
            let bounds = self.space.output_geometry(output)?;
            area.loc.x = area
                .loc
                .x
                .clamp(bounds.loc.x, bounds.loc.x + bounds.size.w.saturating_sub(1));
            area.loc.y = area
                .loc
                .y
                .clamp(bounds.loc.y, bounds.loc.y + bounds.size.h.saturating_sub(1));
            area.size.w = area
                .size
                .w
                .max(1)
                .min((bounds.loc.x + bounds.size.w - area.loc.x).max(1));
            area.size.h = area
                .size
                .h
                .max(1)
                .min((bounds.loc.y + bounds.size.h - area.loc.y).max(1));
            Some(area)
        }
    }
    pub fn reflow_expanded(&mut self) {
        let windows: Vec<_> = self.space.elements().cloned().collect();
        for window in windows {
            #[cfg(feature = "xwayland")]
            if let Some(x11) = window.x11_surface() {
                let fs = x11.is_fullscreen();
                if (fs || x11.is_maximized())
                    && self
                        .output_area(fs)
                        .is_some_and(|area| area != x11.geometry())
                {
                    self.set_expanded(window, fs, true);
                }
                continue;
            }
            let Some(top) = window.toplevel() else {
                continue;
            };
            let (fullscreen, maximized, size) = top.with_pending_state(|s| {
                (
                    s.states.contains(xdg_toplevel::State::Fullscreen),
                    s.states.contains(xdg_toplevel::State::Maximized),
                    s.size,
                )
            });
            if (fullscreen || maximized)
                && self.output_area(fullscreen).is_some_and(|rect| {
                    Some(rect.size) != size
                        || self.space.element_location(&window) != Some(rect.loc)
                })
            {
                self.set_expanded(window, fullscreen, true);
            }
        }
    }
    pub fn set_expanded(&mut self, window: Window, fullscreen: bool, enabled: bool) {
        let Some(location) = self.space.element_location(&window) else {
            return;
        };
        let target = if enabled {
            if !self.saved_geometry.iter().any(|(w, _)| w == &window) {
                self.saved_geometry.push((
                    window.clone(),
                    Rectangle::new(location, window.geometry().size),
                ));
            }
            self.output_area(fullscreen)
        } else {
            self.saved_geometry
                .iter()
                .position(|(w, _)| w == &window)
                .map(|i| self.saved_geometry.remove(i).1)
        };
        let Some(rect) = target else {
            return;
        };
        #[cfg(feature = "xwayland")]
        if let Some(x11) = window.x11_surface() {
            if x11.is_override_redirect() {
                return;
            }
            if let Err(error) = x11
                .set_fullscreen(enabled && fullscreen)
                .and_then(|_| x11.set_maximized(enabled && !fullscreen))
            {
                tracing::warn!(%error,"X11 expansion flags failed");
            }
            if let Err(error) = x11.configure(rect) {
                tracing::warn!(%error,"X11 expansion configure failed");
                return;
            }
            self.space.map_element(window, rect.loc, false);
            return;
        }
        let Some(top) = window.toplevel() else {
            return;
        };
        top.with_pending_state(|s| {
            s.states.unset(xdg_toplevel::State::Fullscreen);
            s.states.unset(xdg_toplevel::State::Maximized);
            if enabled {
                s.states.set(if fullscreen {
                    xdg_toplevel::State::Fullscreen
                } else {
                    xdg_toplevel::State::Maximized
                });
            }
            s.size = (rect.size.w > 0 && rect.size.h > 0).then_some(rect.size);
        });
        top.send_configure();
        self.space.map_element(window, rect.loc, false);
    }
    pub fn execute_action(&mut self, action: Action) {
        if self.session_lock.is_locked() && !matches!(action, Action::SwitchVt(_)) {
            return;
        }
        match action {
            Action::SwitchVt(n) => {
                if self.native_session && (1..=12).contains(&n) {
                    self.pending_vt = Some(n);
                } else {
                    tracing::debug!(vt = n, "VT action unavailable for this backend");
                }
            }
            Action::Terminal => self.spawn_terminal(),
            Action::Exit => self.running = false,
            Action::Close => {
                let focused = self.focused_window();
                self.dismiss_popups();
                if let Some(window) = focused {
                    if let Some(top) = window.toplevel() {
                        top.send_close();
                    }
                    #[cfg(feature = "xwayland")]
                    if let Some(x11) = window.x11_surface() {
                        if let Err(error) = x11.close() {
                            tracing::warn!(%error,"X11 close failed");
                        }
                    }
                }
            }
            Action::Reload => match self.config_path.as_ref() {
                Some(path) => match crate::config::Config::load(path, true).and_then(|config| {
                    anyhow::ensure!(
                        config.xwayland == self.config.xwayland,
                        "changing xwayland requires restart"
                    );
                    anyhow::ensure!(
                        config.allow_session_lock == self.config.allow_session_lock,
                        "changing allow_session_lock requires restart"
                    );
                    let bindings = config.compiled_bindings()?;
                    Ok((config, bindings))
                }) {
                    Ok((config, bindings)) => {
                        self.bindings = bindings;
                        // Enabling the protocol requires restart; disabling is immediate.
                        self.screencopy.enabled &= config.allow_screencopy;
                        self.config = config;
                        tracing::info!("configuration reloaded");
                    }
                    Err(error) => {
                        tracing::warn!(%error, "reload rejected; keeping previous configuration")
                    }
                },
                None => tracing::warn!("reload has no configured path"),
            },
            Action::FocusNext => {
                let next = self.space.elements().next().cloned();
                self.focus_window(next);
            }
            Action::Workspace(n) => self.switch_workspace(n),
            Action::SendToWorkspace(n) => self.send_to_workspace(n),
            Action::Maximize | Action::Fullscreen => {
                if let Some(window) = self.focused_window() {
                    let fs = action == Action::Fullscreen;
                    let enabled = window.toplevel().is_some_and(|top| {
                        top.with_pending_state(|s| {
                            !s.states.contains(if fs {
                                xdg_toplevel::State::Fullscreen
                            } else {
                                xdg_toplevel::State::Maximized
                            })
                        })
                    });
                    #[cfg(feature = "xwayland")]
                    let enabled = window
                        .x11_surface()
                        .map(|x11| {
                            if fs {
                                !x11.is_fullscreen()
                            } else {
                                !x11.is_maximized()
                            }
                        })
                        .unwrap_or(enabled);
                    self.set_expanded(window, fs, enabled);
                }
            }
        }
    }
    pub fn window_location(&self, window: &Window) -> Option<Point<i32, Logical>> {
        self.space.element_location(window).or_else(|| {
            self.parked
                .iter()
                .flatten()
                .find(|(w, _)| w == window)
                .map(|(_, loc)| *loc)
        })
    }
}
