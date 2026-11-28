use crate::state::CompositorState;
use smithay::{
    input::{SeatHandler, SeatState},
    reexports::wayland_server::protocol::wl_surface::WlSurface,
};
impl SeatHandler for CompositorState {
    type KeyboardFocus = crate::protocols::keyboard_focus::KeyboardFocus;
    type PointerFocus = WlSurface;
    type TouchFocus = WlSurface;
    fn seat_state(&mut self) -> &mut SeatState<Self> {
        &mut self.seat_state
    }
    fn cursor_image(
        &mut self,
        _: &smithay::input::Seat<Self>,
        image: smithay::input::pointer::CursorImageStatus,
    ) {
        self.cursor = image;
    }
    fn focus_changed(
        &mut self,
        seat: &smithay::input::Seat<Self>,
        focused: Option<&Self::KeyboardFocus>,
    ) {
        use smithay::reexports::wayland_server::Resource;
        smithay::wayland::selection::primary_selection::set_primary_focus(
            &self.display_handle,
            seat,
            focused.and_then(|focus| focus.surface.client()),
        );
        smithay::wayland::selection::data_device::set_data_device_focus(
            &self.display_handle,
            seat,
            focused.and_then(|focus| focus.surface.client()),
        );
    }
}

smithay::delegate_seat!(CompositorState);
