//! Shared client I/O and compositor maintenance, independent of output backend.
use crate::state::{ClientState, CompositorState};
use anyhow::{Context, Result};
use smithay::{
    input::pointer::{CursorImageStatus, MotionEvent},
    reexports::wayland_server::{Display, ListeningSocket, Resource},
    utils::SERIAL_COUNTER,
};
use std::{sync::Arc, time::Duration};
pub fn bind_socket(state: &mut CompositorState, name: Option<&str>) -> Result<ListeningSocket> {
    let listener = match name {
        Some(name) => ListeningSocket::bind(name),
        None => ListeningSocket::bind_auto("wayland", 1..64),
    }
    .context("bind Wayland socket; check XDG_RUNTIME_DIR")?;
    state
        .session_lock
        .enable(state.config.allow_session_lock && !state.native_session);
    state.socket_name = listener
        .socket_name()
        .context("socket has no name")?
        .to_owned();
    tracing::info!(wayland_display=?state.socket_name,"Kerf listening; pass WAYLAND_DISPLAY to clients");
    #[cfg(feature = "xwayland")]
    if state.config.xwayland {
        crate::xwayland::start(state)?;
    }
    Ok(listener)
}
pub fn dispatch(
    display: &mut Display<CompositorState>,
    listener: &ListeningSocket,
    state: &mut CompositorState,
    elapsed: Duration,
) -> Result<()> {
    for _ in 0..32 {
        let Some(stream) = listener.accept().context("accept Wayland client")? else {
            break;
        };
        if let Err(error) = state
            .display_handle
            .insert_client(stream, Arc::new(ClientState::default()))
        {
            tracing::warn!(%error,"cannot insert client");
        }
    }
    display
        .dispatch_clients(state)
        .context("dispatch Wayland clients")?;
    if std::mem::take(&mut state.dnd_pending_motion) {
        if let Some(pointer) = state.seat.get_pointer() {
            let focus = state.surface_under_pointer();
            let event = MotionEvent {
                location: state.pointer_location,
                serial: SERIAL_COUNTER.next_serial(),
                time: elapsed.as_millis() as u32,
            };
            pointer.motion(state, focus, &event);
            pointer.frame(state);
        }
    }
    state.reflow_expanded();
    state.space.refresh();
    state.popups.cleanup();
    if state.popup_grab.as_ref().is_some_and(|g| g.has_ended()) {
        state.popup_grab = None;
        if let Some(keyboard) = state.seat.get_keyboard() {
            keyboard.unset_grab(state);
        }
        if let Some(pointer) = state.seat.get_pointer() {
            pointer.unset_grab(
                state,
                SERIAL_COUNTER.next_serial(),
                elapsed.as_millis() as u32,
            );
        }
        state.restore_focus();
    }
    state.enforce_lock_focus();
    state.reap_children();
    if matches!(&state.cursor,CursorImageStatus::Surface(s) if !s.is_alive()) {
        state.cursor = CursorImageStatus::default_named();
    }
    if state.drag_icon.as_ref().is_some_and(|s| !s.is_alive()) {
        state.drag_icon = None;
    }
    Ok(())
}
