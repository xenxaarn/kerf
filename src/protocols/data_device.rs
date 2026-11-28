//! Client-owned clipboard/primary selections and DnD. Smithay validates serials,
//! negotiates actions and forwards data FDs; Kerf never reads clipboard content.
use crate::state::CompositorState;
use smithay::{
    input::Seat,
    wayland::selection::{
        data_device::{
            ClientDndGrabHandler, DataDeviceHandler, DataDeviceState, ServerDndGrabHandler,
        },
        SelectionHandler,
    },
};
impl SelectionHandler for CompositorState {
    type SelectionUserData = ();
}
impl DataDeviceHandler for CompositorState {
    fn data_device_state(&self) -> &DataDeviceState {
        &self.data_device
    }
}
impl ClientDndGrabHandler for CompositorState {
    fn started(
        &mut self,
        _: Option<smithay::reexports::wayland_server::protocol::wl_data_source::WlDataSource>,
        icon: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
        _: Seat<Self>,
    ) {
        self.dnd_pending_motion = true;
        self.drag_icon = icon;
        self.moving = None;
        self.finish_resize();
    }
    fn dropped(
        &mut self,
        _: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
        validated: bool,
        _: Seat<Self>,
    ) {
        self.drag_icon = None;
        tracing::debug!(validated, "client drag finished");
    }
}
impl smithay::wayland::selection::primary_selection::PrimarySelectionHandler for CompositorState {
    fn primary_selection_state(
        &self,
    ) -> &smithay::wayland::selection::primary_selection::PrimarySelectionState {
        &self.primary_selection
    }
}
smithay::delegate_primary_selection!(CompositorState);
impl ServerDndGrabHandler for CompositorState {
    fn send(&mut self, _: String, _: std::os::fd::OwnedFd, _: Seat<Self>) {}
}
smithay::delegate_data_device!(CompositorState);
