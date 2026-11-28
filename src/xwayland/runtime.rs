use crate::state::CompositorState;
use anyhow::{Context, Result};
use smithay::{
    desktop::Window,
    reexports::wayland_server::protocol::wl_surface::WlSurface,
    utils::{Logical, Rectangle},
    wayland::{
        seat::WaylandFocus,
        xwayland_shell::{XWaylandShellHandler, XWaylandShellState},
    },
    xwayland::{
        xwm::{Reorder, ResizeEdge, XwmId},
        X11Surface, X11Wm, XWayland, XWaylandEvent, XwmHandler,
    },
};

pub struct Runtime {
    pub shell: XWaylandShellState,
    pub wm: Option<X11Wm>,
    pub display: Option<u32>,
    pub windows: Vec<Window>,
}
impl Runtime {
    pub fn new(handle: &smithay::reexports::wayland_server::DisplayHandle) -> Self {
        Self {
            shell: XWaylandShellState::new::<CompositorState>(handle),
            wm: None,
            display: None,
            windows: Vec::new(),
        }
    }
}
pub fn start(state: &mut CompositorState) -> Result<()> {
    // Xvfb -displayfd may own a socket without a lockfile. Do not let the
    // upstream lockfile-only auto-selector unlink an existing host socket.
    let display = (0..33)
        .find(|number| {
            let socket = format!("/tmp/.X11-unix/X{number}");
            let lock = format!("/tmp/.X{number}-lock");
            [socket,lock].iter().all(|path|matches!(std::fs::symlink_metadata(path),Err(error) if error.kind()==std::io::ErrorKind::NotFound))
        })
        .ok_or_else(|| anyhow::anyhow!("no unused X11 display slot"))?;
    let (server, client) = XWayland::spawn(
        &state.display_handle,
        Some(display),
        std::iter::empty::<(&str, &str)>(),
        true,
        std::process::Stdio::null(),
        std::process::Stdio::inherit(),
        |_| {},
    )
    .context("start Xwayland")?;
    state
        .loop_handle
        .insert_source(server, move |event, _, state| match event {
            XWaylandEvent::Ready {
                x11_socket,
                display_number,
            } => match X11Wm::start_wm(state.loop_handle.clone(), x11_socket, client.clone()) {
                Ok(wm) => {
                    state.xwayland.wm = Some(wm);
                    state.xwayland.display = Some(display_number);
                    tracing::info!(display = display_number, "Xwayland ready");
                }
                Err(error) => tracing::error!(%error,"Xwayland window manager failed"),
            },
            XWaylandEvent::Error => {
                state.xwayland.display = None;
                tracing::error!("Xwayland startup failed");
            }
        })
        .map_err(|error| anyhow::anyhow!("register Xwayland: {error}"))?;
    Ok(())
}
pub fn committed(state: &mut CompositorState, surface: &WlSurface) {
    let Some(window) = state
        .xwayland
        .windows
        .iter()
        .find(|window| window.wl_surface().is_some_and(|s| &*s == surface))
        .cloned()
    else {
        return;
    };
    tracing::debug!(surface=?surface,"X11 surface committed");
    window.on_commit();
    state.resize_committed(&window);
    let mapped = smithay::backend::renderer::utils::with_renderer_surface_state(surface, |s| {
        s.buffer().is_some()
    })
    .unwrap_or(false);
    let parked = state.parked.iter().flatten().any(|(w, _)| w == &window);
    if mapped && !parked && state.space.element_location(&window).is_none() {
        if let Some(x11) = window.x11_surface() {
            let location = x11.geometry().loc;
            let managed = !x11.is_override_redirect();
            state.space.map_element(window.clone(), location, true);
            if managed {
                state.focus_window(Some(window));
            }
        }
    } else if !mapped {
        state.forget_window(&window);
    }
}
impl XWaylandShellHandler for CompositorState {
    fn xwayland_shell_state(&mut self) -> &mut XWaylandShellState {
        &mut self.xwayland.shell
    }
    fn surface_associated(&mut self, _: XwmId, surface: WlSurface, _: X11Surface) {
        committed(self, &surface);
    }
}
impl XwmHandler for CompositorState {
    fn xwm_state(&mut self, id: XwmId) -> &mut X11Wm {
        // start_wm registers callbacks, then we store its return value before the
        // next dispatch. The sole XWM is retained through disconnect callbacks.
        match self.xwayland.wm.as_mut() {
            Some(wm) if wm.id() == id => wm,
            _ => unreachable!("XWM callback without its registered manager"),
        }
    }
    fn new_window(&mut self, _: XwmId, window: X11Surface) {
        tracing::debug!(id = window.window_id(), "X11 window created");
        self.xwayland.windows.push(Window::new_x11_window(window));
    }
    fn new_override_redirect_window(&mut self, id: XwmId, window: X11Surface) {
        self.new_window(id, window);
    }
    fn map_window_request(&mut self, _: XwmId, window: X11Surface) {
        tracing::debug!(id = window.window_id(), "X11 map requested");
        let mut geometry = window.geometry();
        geometry.loc = crate::layout::configured_location(
            self.space.elements().count(),
            &self.config.placement,
        );
        geometry.size.w = geometry.size.w.clamp(1, 16384);
        geometry.size.h = geometry.size.h.clamp(1, 16384);
        if let Err(error) = window
            .configure(geometry)
            .and_then(|_| window.set_mapped(true))
        {
            tracing::warn!(%error,"X11 mapping rejected");
        }
    }
    fn mapped_override_redirect_window(&mut self, _: XwmId, window: X11Surface) {
        if let Some(surface) = window.wl_surface() {
            committed(self, &surface);
        }
    }
    fn unmapped_window(&mut self, _: XwmId, window: X11Surface) {
        if let Some(element) = self
            .xwayland
            .windows
            .iter()
            .find(|w| w.x11_surface() == Some(&window))
            .cloned()
        {
            self.forget_window(&element);
        }
        if !window.is_override_redirect() {
            if let Err(error) = window.set_mapped(false) {
                tracing::debug!(%error,"X11 unmap failed");
            }
        }
    }
    fn destroyed_window(&mut self, id: XwmId, window: X11Surface) {
        self.unmapped_window(id, window.clone());
        self.xwayland
            .windows
            .retain(|w| w.x11_surface() != Some(&window));
    }
    fn configure_request(
        &mut self,
        _: XwmId,
        window: X11Surface,
        x: Option<i32>,
        y: Option<i32>,
        w: Option<u32>,
        h: Option<u32>,
        _: Option<Reorder>,
    ) {
        let mut rect = window.geometry();
        if let Some(x) = x {
            rect.loc.x = x.clamp(-32768, 32768);
        }
        if let Some(y) = y {
            rect.loc.y = y.clamp(-32768, 32768);
        }
        if let Some(w) = w {
            rect.size.w = w.clamp(1, 16384) as i32;
        }
        if let Some(h) = h {
            rect.size.h = h.clamp(1, 16384) as i32;
        }
        if let Err(error) = window.configure(rect) {
            tracing::warn!(%error,"X11 configure failed");
        }
    }
    fn configure_notify(
        &mut self,
        _: XwmId,
        window: X11Surface,
        rect: Rectangle<i32, Logical>,
        _: Option<u32>,
    ) {
        if let Some(element) = self
            .xwayland
            .windows
            .iter()
            .find(|w| w.x11_surface() == Some(&window))
            .cloned()
        {
            if self.space.element_location(&element).is_some() {
                self.space.map_element(element, rect.loc, false);
            }
        }
    }
    // Untrusted X11 moveresize requests are deliberately not granted without a
    // validated compositor grab. Super+drag is the supported move policy.
    fn resize_request(&mut self, _: XwmId, _: X11Surface, _: u32, _: ResizeEdge) {
        tracing::debug!("X11 client resize request denied by policy");
    }
    fn move_request(&mut self, _: XwmId, _: X11Surface, _: u32) {
        tracing::debug!("X11 client move request denied by policy");
    }
    fn maximize_request(&mut self, _: XwmId, window: X11Surface) {
        self.expand_x11(window, false, true);
    }
    fn unmaximize_request(&mut self, _: XwmId, window: X11Surface) {
        self.expand_x11(window, false, false);
    }
    fn fullscreen_request(&mut self, _: XwmId, window: X11Surface) {
        self.expand_x11(window, true, true);
    }
    fn unfullscreen_request(&mut self, _: XwmId, window: X11Surface) {
        self.expand_x11(window, true, false);
    }
    fn disconnected(&mut self, _: XwmId) {
        self.xwayland.display = None;
        for window in std::mem::take(&mut self.xwayland.windows) {
            self.forget_window(&window);
        }
        tracing::warn!("Xwayland disconnected; native clients remain available");
    }
}
smithay::delegate_xwayland_shell!(CompositorState);

impl CompositorState {
    fn expand_x11(&mut self, surface: X11Surface, fullscreen: bool, enabled: bool) {
        if let Some(window) = self
            .xwayland
            .windows
            .iter()
            .find(|window| window.x11_surface() == Some(&surface))
            .cloned()
        {
            self.set_expanded(window, fullscreen, enabled);
        }
    }
}
