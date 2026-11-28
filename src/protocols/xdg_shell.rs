use crate::state::CompositorState;
use smithay::{
    input::Seat,
    reexports::wayland_server::protocol::wl_seat::WlSeat,
    utils::Serial,
    wayland::shell::xdg::{
        PopupSurface, PositionerState, ToplevelSurface, XdgShellHandler, XdgShellState,
    },
};
impl XdgShellHandler for CompositorState {
    fn xdg_shell_state(&mut self) -> &mut XdgShellState {
        &mut self.xdg_shell
    }
    fn new_toplevel(&mut self, surface: ToplevelSurface) {
        surface.send_configure();
    }
    fn toplevel_destroyed(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.forget_window(&window);
        }
    }
    fn move_request(&mut self, surface: ToplevelSurface, seat: WlSeat, serial: Serial) {
        tracing::debug!(?serial, "xdg move request");
        if Seat::<Self>::from_resource(&seat).as_ref() != Some(&self.seat) {
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        if !pointer.has_grab(serial) {
            tracing::debug!(?serial, "reject move without matching pointer grab");
            return;
        }
        let Some(start) = pointer.grab_start_data() else {
            return;
        };
        let Some((focus, _)) = start.focus else {
            tracing::debug!("reject move: grab has no focus");
            return;
        };
        use smithay::reexports::wayland_server::Resource;
        if focus.id().same_client_as(&surface.wl_surface().id()) {
            let window = self
                .space
                .elements()
                .find(|w| w.toplevel() == Some(&surface))
                .cloned();
            if let Some(window) = window {
                tracing::debug!(location = ?self.pointer_location, "accept xdg move");
                self.begin_move_at(window, start.location);
            }
        }
    }
    fn resize_request(
        &mut self,
        surface: ToplevelSurface,
        seat: WlSeat,
        serial: Serial,
        edges: smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge,
    ) {
        if Seat::<Self>::from_resource(&seat).as_ref() != Some(&self.seat) {
            return;
        }
        let Some(pointer) = self.seat.get_pointer() else {
            return;
        };
        if !pointer.has_grab(serial) {
            return;
        }
        let Some(start) = pointer.grab_start_data() else {
            return;
        };
        let Some((focus, _)) = start.focus else {
            return;
        };
        use smithay::reexports::wayland_server::Resource;
        if !focus.id().same_client_as(&surface.wl_surface().id()) {
            return;
        }
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.begin_resize(window, start.location, edges);
        }
    }
    fn ack_configure(
        &mut self,
        surface: smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
        configure: smithay::wayland::shell::xdg::Configure,
    ) {
        if let smithay::wayland::shell::xdg::Configure::Toplevel(configure) = configure {
            if let Some(resize) = self.resizing.as_mut() {
                if resize
                    .window
                    .toplevel()
                    .is_some_and(|t| t.wl_surface() == &surface)
                    && resize
                        .final_serial
                        .is_some_and(|serial| configure.serial >= serial)
                {
                    resize.final_acked = true;
                }
            }
        }
    }
    fn maximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.set_expanded(window, false, true);
        } else {
            self.configure_initial_expansion(&surface, false, true);
        }
    }
    fn unmaximize_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.set_expanded(window, false, false);
        } else {
            self.configure_initial_expansion(&surface, false, false);
        }
    }
    fn fullscreen_request(
        &mut self,
        surface: ToplevelSurface,
        _: Option<smithay::reexports::wayland_server::protocol::wl_output::WlOutput>,
    ) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.set_expanded(window, true, true);
        } else {
            self.configure_initial_expansion(&surface, true, true);
        }
    }
    fn unfullscreen_request(&mut self, surface: ToplevelSurface) {
        if let Some(window) = self.window_for_surface(surface.wl_surface()) {
            self.set_expanded(window, true, false);
        } else {
            self.configure_initial_expansion(&surface, true, false);
        }
    }
    fn new_popup(&mut self, surface: PopupSurface, positioner: PositionerState) {
        surface.with_pending_state(|state| {
            state.geometry = positioner.get_geometry();
            state.positioner = positioner;
        });
        if let Err(error) = self
            .popups
            .track_popup(smithay::desktop::PopupKind::Xdg(surface.clone()))
        {
            tracing::warn!(%error,"cannot track popup");
            surface.send_popup_done();
        }
    }
    fn grab(&mut self, surface: PopupSurface, seat: WlSeat, serial: Serial) {
        if self.session_lock.is_locked() {
            surface.send_popup_done();
            return;
        }
        use smithay::{
            desktop::{find_popup_root_surface, PopupKeyboardGrab, PopupKind, PopupPointerGrab},
            input::pointer::Focus,
            reexports::wayland_server::Resource,
        };
        if Seat::<Self>::from_resource(&seat).as_ref() != Some(&self.seat) {
            return;
        }
        let valid = self.last_input.as_ref().is_some_and(|(s, focus)| {
            *s == serial && focus.id().same_client_as(&surface.wl_surface().id())
        });
        if !valid {
            surface.send_popup_done();
            return;
        }
        let kind = PopupKind::Xdg(surface.clone());
        let Ok(root) = find_popup_root_surface(&kind) else {
            surface.send_popup_done();
            return;
        };
        let seat = self.seat.clone();
        match self.popups.grab_popup(root.into(), kind, &seat, serial) {
            Ok(grab) => {
                self.popup_grab = Some(grab.clone());
                if let Some(keyboard) = seat.get_keyboard() {
                    keyboard.set_focus(self, grab.current_grab(), serial);
                    keyboard.set_grab(self, PopupKeyboardGrab::new(&grab), serial);
                }
                if let Some(pointer) = seat.get_pointer() {
                    pointer.set_grab(self, PopupPointerGrab::new(&grab), serial, Focus::Keep);
                }
            }
            Err(error) => {
                tracing::warn!(%error,"popup grab rejected");
                surface.send_popup_done();
            }
        }
    }
    fn reposition_request(
        &mut self,
        surface: PopupSurface,
        positioner: PositionerState,
        token: u32,
    ) {
        self.position_popup(&surface, positioner);
        surface.send_repositioned(token);
    }
}

smithay::delegate_xdg_shell!(CompositorState);

impl CompositorState {
    fn configure_initial_expansion(
        &self,
        surface: &ToplevelSurface,
        fullscreen: bool,
        enabled: bool,
    ) {
        use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State;
        surface.with_pending_state(|s| {
            s.states.unset(State::Fullscreen);
            s.states.unset(State::Maximized);
            if enabled {
                s.states.set(if fullscreen {
                    State::Fullscreen
                } else {
                    State::Maximized
                });
            }
            s.size = if enabled {
                self.output_area(fullscreen).map(|r| r.size)
            } else {
                None
            };
        });
        surface.send_configure();
    }
    pub fn position_popup(&self, surface: &PopupSurface, positioner: PositionerState) {
        use smithay::desktop::{find_popup_root_surface, get_popup_toplevel_coords, PopupKind};
        let kind = PopupKind::Xdg(surface.clone());
        let root = find_popup_root_surface(&kind).ok();
        let location = root
            .as_ref()
            .and_then(|root| self.window_for_surface(root))
            .and_then(|window| self.window_location(&window))
            .or_else(|| {
                let root = root.as_ref()?;
                let output = self.space.outputs().next()?;
                let map = smithay::desktop::layer_map_for_output(output);
                let layer =
                    map.layer_for_surface(root, smithay::desktop::WindowSurfaceType::TOPLEVEL)?;
                map.layer_geometry(layer).map(|geo| geo.loc)
            });
        let geometry = match (self.output_area(true), location) {
            (Some(mut area), Some(location)) => {
                area.loc -= location + get_popup_toplevel_coords(&kind);
                positioner.get_unconstrained_geometry(area)
            }
            _ => positioner.get_geometry(),
        };
        surface.with_pending_state(|state| {
            state.positioner = positioner;
            state.geometry = geometry;
        });
    }
}

// Kerf deliberately negotiates client-side decorations; it does not claim to
// draw server-side title bars. This keeps client resize/move controls available.
impl smithay::wayland::shell::xdg::decoration::XdgDecorationHandler for CompositorState {
    fn new_decoration(&mut self, top: ToplevelSurface) {
        self.unset_mode(top);
    }
    fn request_mode(
        &mut self,
        top: ToplevelSurface,
        _:smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode,
    ) {
        self.unset_mode(top);
    }
    fn unset_mode(&mut self, top: ToplevelSurface) {
        top.with_pending_state(|s|s.decoration_mode=Some(smithay::reexports::wayland_protocols::xdg::decoration::zv1::server::zxdg_toplevel_decoration_v1::Mode::ClientSide));
        top.send_configure();
    }
}
smithay::delegate_xdg_decoration!(CompositorState);
