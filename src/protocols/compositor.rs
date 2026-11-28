use crate::state::{ClientState, CompositorState};
use smithay::{
    backend::renderer::utils::on_commit_buffer_handler,
    desktop::Window,
    reexports::wayland_server::{
        protocol::{wl_buffer::WlBuffer, wl_surface::WlSurface},
        Client,
    },
    wayland::{
        buffer::BufferHandler,
        compositor::{CompositorClientState, CompositorHandler, CompositorState as CoreState},
        shm::{ShmHandler, ShmState},
    },
};
#[derive(Default)]
struct GeometryOffset(std::sync::Mutex<smithay::utils::Point<i32, smithay::utils::Logical>>);
impl CompositorHandler for CompositorState {
    fn compositor_state(&mut self) -> &mut CoreState {
        &mut self.core
    }
    fn client_compositor_state<'a>(&self, client: &'a Client) -> &'a CompositorClientState {
        #[cfg(feature = "xwayland")]
        if let Some(data) = client.get_data::<smithay::xwayland::XWaylandClientData>() {
            return &data.compositor_state;
        }
        match client.get_data::<ClientState>() {
            Some(data) => &data.compositor,
            // All client insertion is centralized and uses ClientState. A mismatch
            // is a server programming error, not malformed client protocol input.
            None => unreachable!("Kerf inserted a client without ClientState"),
        }
    }
    fn commit(&mut self, surface: &WlSurface) {
        on_commit_buffer_handler::<Self>(surface);
        self.popups.commit(surface);
        if let Some(smithay::desktop::PopupKind::Xdg(popup)) = self.popups.find_popup(surface) {
            if !popup.is_initial_configure_sent() {
                let positioner = popup.with_pending_state(|s| s.positioner);
                self.position_popup(&popup, positioner);
                if let Err(error) = popup.send_configure() {
                    tracing::warn!(%error,"popup configure failed");
                }
            }
        }
        self.layer_commit(surface);
        let mut root = surface.clone();
        while let Some(parent) = smithay::wayland::compositor::get_parent(&root) {
            root = parent;
        }
        #[cfg(feature = "xwayland")]
        crate::xwayland::committed(self, &root);
        let Some(top) = self
            .xdg_shell
            .toplevel_surfaces()
            .iter()
            .find(|t| t.wl_surface() == &root)
            .cloned()
        else {
            return;
        };
        let mapped = smithay::backend::renderer::utils::with_renderer_surface_state(&root, |s| {
            s.buffer().is_some()
        })
        .unwrap_or(false);
        let existing = self.window_for_surface(&root);
        match (mapped, existing) {
            (true, Some(window)) => {
                window.on_commit();
                let geometry = window.geometry().loc - window.bbox().loc;
                let previous = window.user_data().get::<GeometryOffset>().and_then(|data| {
                    data.0
                        .lock()
                        .ok()
                        .map(|mut old| std::mem::replace(&mut *old, geometry))
                });
                if self.resizing.is_none() && !self.saved_geometry.iter().any(|(w, _)| w == &window)
                {
                    if let Some(previous) = previous {
                        if geometry != previous {
                            if let Some(loc) = self.space.element_location(&window) {
                                self.space.map_element(
                                    window.clone(),
                                    loc + geometry - previous,
                                    false,
                                );
                            }
                            for (w, loc) in self.parked.iter_mut().flatten() {
                                if w == &window {
                                    *loc += geometry - previous;
                                }
                            }
                        }
                    }
                }
                self.resize_committed(&window);
            }
            (true, None) => {
                let window = Window::new_wayland_window(top);
                window.on_commit();
                window.user_data().insert_if_missing(|| {
                    GeometryOffset(std::sync::Mutex::new(
                        window.geometry().loc - window.bbox().loc,
                    ))
                });
                let location = crate::layout::configured_location(
                    self.space.elements().len(),
                    &self.config.placement,
                );
                let location = if let Some(area) = self.output_area(false) {
                    (location.x.max(area.loc.x), location.y.max(area.loc.y)).into()
                } else {
                    location
                };
                // Space locations refer to xdg window geometry, not the outer
                // buffer. Preserve configured outer placement for CSD shadows/title bars.
                let location = location + window.geometry().loc - window.bbox().loc;
                self.space.map_element(window.clone(), location, true);
                use smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::State;
                let (fullscreen, maximized) = window
                    .toplevel()
                    .map(|t| {
                        t.with_pending_state(|s| {
                            (
                                s.states.contains(State::Fullscreen),
                                s.states.contains(State::Maximized),
                            )
                        })
                    })
                    .unwrap_or((false, false));
                if fullscreen || maximized {
                    // No normal-size buffer has existed yet: a zero restore size
                    // means let the client choose its normal size when restored.
                    self.saved_geometry.push((
                        window.clone(),
                        smithay::utils::Rectangle::new(location, (0, 0).into()),
                    ));
                    self.set_expanded(window.clone(), fullscreen, true);
                }
                self.focus_window(Some(window));
            }
            (false, Some(window)) => {
                self.forget_window(&window);
            }
            (false, None) => {}
        }
    }
}
impl BufferHandler for CompositorState {
    fn buffer_destroyed(&mut self, _: &WlBuffer) {}
}
impl ShmHandler for CompositorState {
    fn shm_state(&self) -> &ShmState {
        &self.shm
    }
}

smithay::delegate_compositor!(CompositorState);
smithay::delegate_shm!(CompositorState);

smithay::delegate_viewporter!(CompositorState);
