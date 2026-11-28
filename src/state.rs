use smithay::{
    desktop::{Space, Window},
    input::{Seat, SeatState},
    reexports::wayland_server::{
        backend::{ClientData, ClientId, DisconnectReason},
        DisplayHandle,
    },
    wayland::{
        compositor::{CompositorClientState, CompositorState as CoreState},
        shell::xdg::XdgShellState,
        shm::ShmState,
    },
};

pub struct CompositorState {
    #[cfg(feature = "xwayland")]
    pub xwayland: crate::xwayland::Runtime,
    pub config: crate::config::Config,
    pub bindings: std::collections::HashMap<crate::bindings::Chord, crate::bindings::Action>,
    pub last_input: Option<(
        smithay::utils::Serial,
        smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    )>,
    pub config_path: Option<std::path::PathBuf>,
    pub active_workspace: usize,
    pub parked: Vec<Vec<(Window, smithay::utils::Point<i32, smithay::utils::Logical>)>>,
    pub decorations: smithay::wayland::shell::xdg::decoration::XdgDecorationState,
    pub layer_shell: smithay::wayland::shell::wlr_layer::WlrLayerShellState,
    pub layers: Vec<smithay::desktop::LayerSurface>,
    pub output_bound_layers: std::collections::HashSet<
        smithay::reexports::wayland_server::protocol::wl_surface::WlSurface,
    >,
    pub popup_grab: Option<smithay::desktop::PopupGrab<Self>>,
    pub popups: smithay::desktop::PopupManager,
    pub resizing: Option<crate::layout::resize::Resize>,
    pub saved_geometry: Vec<(
        Window,
        smithay::utils::Rectangle<i32, smithay::utils::Logical>,
    )>,
    pub display_handle: DisplayHandle,
    pub loop_handle: calloop::LoopHandle<'static, Self>,
    pub core: CoreState,
    pub output_manager: smithay::wayland::output::OutputManagerState,
    pub xdg_shell: XdgShellState,
    pub shm: ShmState,
    pub viewporter: smithay::wayland::viewporter::ViewporterState,
    pub primary_selection: smithay::wayland::selection::primary_selection::PrimarySelectionState,
    pub dnd_pending_motion: bool,
    pub drag_icon: Option<smithay::reexports::wayland_server::protocol::wl_surface::WlSurface>,
    pub cursor: smithay::input::pointer::CursorImageStatus,
    pub data_device: smithay::wayland::selection::data_device::DataDeviceState,
    pub seat_state: SeatState<Self>,
    pub seat: Seat<Self>,
    pub space: Space<Window>,
    pub running: bool,
    pub native_session: bool,
    pub screencopy: crate::protocols::screencopy::CaptureState,
    pub session_lock: crate::protocols::session_lock::LockRuntime,
    pub pending_vt: Option<u8>,
    pub pointer_location: smithay::utils::Point<f64, smithay::utils::Logical>,
    pub moving: Option<(Window, smithay::utils::Point<f64, smithay::utils::Logical>)>,
    pub socket_name: std::ffi::OsString,
    pub children: Vec<std::process::Child>,
    pub suppressed_keys: std::collections::HashSet<smithay::backend::input::Keycode>,
}
impl CompositorState {
    pub fn new(
        display_handle: DisplayHandle,
        loop_handle: calloop::LoopHandle<'static, Self>,
    ) -> anyhow::Result<Self> {
        let mut seat_state = SeatState::new();
        let mut seat = seat_state.new_wl_seat(&display_handle, "kerf-seat");
        seat.add_keyboard(Default::default(), 200, 25)?;
        seat.add_pointer();
        Ok(Self {
            #[cfg(feature="xwayland")]
            xwayland: crate::xwayland::Runtime::new(&display_handle),
            config: crate::config::Config::default(),
            bindings: crate::config::Config::default().compiled_bindings()?,
            config_path: None, last_input: None, active_workspace: 0, parked: vec![Vec::new(); 9],
            decorations: smithay::wayland::shell::xdg::decoration::XdgDecorationState::new::<Self>(&display_handle),
            layer_shell: smithay::wayland::shell::wlr_layer::WlrLayerShellState::new::<Self>(&display_handle), layers: Vec::new(), output_bound_layers: Default::default(),
            popups: Default::default(), popup_grab: None, resizing: None, saved_geometry: Vec::new(),
            session_lock: crate::protocols::session_lock::LockRuntime::new(&display_handle),
            output_manager: smithay::wayland::output::OutputManagerState::new_with_xdg_output::<Self>(&display_handle),
            core: CoreState::new::<Self>(&display_handle),
            xdg_shell: XdgShellState::new_with_capabilities::<Self>(&display_handle, [smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::WmCapabilities::Maximize,smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::WmCapabilities::Fullscreen]),
            shm: ShmState::new::<Self>(&display_handle, vec![]),
            viewporter: smithay::wayland::viewporter::ViewporterState::new::<Self>(&display_handle),
            primary_selection: smithay::wayland::selection::primary_selection::PrimarySelectionState::new::<Self>(&display_handle),
            drag_icon: None, dnd_pending_motion: false, cursor: smithay::input::pointer::CursorImageStatus::default_named(),
            data_device: smithay::wayland::selection::data_device::DataDeviceState::new::<Self>(
                &display_handle,
            ),
            display_handle,
            loop_handle,
            seat_state,
            seat,
            space: Space::default(),
            running: true,
            native_session: false,
            screencopy: Default::default(),
            pending_vt: None,
            pointer_location: (0.0, 0.0).into(),
            moving: None,
            socket_name: Default::default(),
            children: Vec::new(),
            suppressed_keys: Default::default(),
        })
    }
}
#[derive(Default)]
pub struct ClientState {
    pub compositor: CompositorClientState,
}
impl ClientData for ClientState {
    fn initialized(&self, _: ClientId) {
        tracing::debug!("client connected");
    }
    fn disconnected(&self, _: ClientId, reason: DisconnectReason) {
        tracing::debug!(?reason, "client disconnected");
    }
}
