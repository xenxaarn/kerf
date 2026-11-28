//! Single-output native runtime. Topology changes rebuild the output safely.
use super::device::NativeOutput;
use crate::state::CompositorState;
use anyhow::{Context, Result};
use smithay::{
    backend::{
        drm::DrmEvent,
        libinput::{LibinputInputBackend, LibinputSessionInterface},
        session::{libseat::LibSeatSession, Event, Session},
        udev::UdevBackend,
    },
    reexports::{input::Libinput, wayland_server::Display},
};
use std::{
    cell::RefCell,
    path::PathBuf,
    rc::Rc,
    time::{Duration, Instant},
};

pub fn run(
    socket: Option<&str>,
    config: crate::config::Config,
    path: Option<PathBuf>,
) -> Result<()> {
    config.validate()?;
    anyhow::ensure!(!config.allow_session_lock,"session locking is currently nested-only; native VT/device-loss fail-closed acceptance is pending");
    let mut event_loop = calloop::EventLoop::<CompositorState>::try_new()?;
    let (mut session, notifier) = LibSeatSession::new().context("acquire libseat session")?;
    let changes = Rc::new(RefCell::new(Vec::new()));
    let events = changes.clone();
    event_loop
        .handle()
        .insert_source(notifier, move |event, _, _| events.borrow_mut().push(event))
        .map_err(|e| anyhow::anyhow!("register session: {e}"))?;
    let mut display = Display::<CompositorState>::new()?;
    let mut state = CompositorState::new(display.handle(), event_loop.handle())?;
    let clock = smithay::utils::Clock::<smithay::utils::Monotonic>::new();
    let _presentation = smithay::wayland::presentation::PresentationState::new::<CompositorState>(
        &display.handle(),
        clock.id() as u32,
    );
    state.native_session = true;
    state.bindings = config.compiled_bindings()?;
    state.config = config;
    state.config_path = path;
    let capture = state.config.allow_screencopy;
    crate::protocols::screencopy::register(&mut state, capture);
    let listener = crate::backend::common::bind_socket(&mut state, socket)?;
    let mut ipc = if state.config.allow_ipc {
        Some(crate::ipc::Server::bind(&state.socket_name)?)
    } else {
        None
    };
    let mut input = Libinput::new_with_udev(LibinputSessionInterface::from(session.clone()));
    input
        .udev_assign_seat(&session.seat())
        .map_err(|_| anyhow::anyhow!("assign libinput seat"))?;
    let input_session = session.clone();
    let pressed_buttons = Rc::new(RefCell::new(std::collections::HashSet::new()));
    let input_buttons = pressed_buttons.clone();
    event_loop
        .handle()
        .insert_source(
            LibinputInputBackend::new(input.clone()),
            move |event, _, state| {
                if !input_session.is_active() {
                    return;
                }
                use smithay::backend::input::{ButtonState, InputEvent, PointerButtonEvent};
                if let InputEvent::PointerButton { ref event } = event {
                    match event.state() {
                        ButtonState::Pressed => {
                            input_buttons.borrow_mut().insert(event.button_code());
                        }
                        ButtonState::Released => {
                            input_buttons.borrow_mut().remove(&event.button_code());
                        }
                    }
                }
                let size = state
                    .space
                    .outputs()
                    .next()
                    .and_then(|o| o.current_mode())
                    .map(|m| m.size.to_logical(1))
                    .unwrap_or_else(|| (1, 1).into());
                crate::backend::input::process(state, event, size);
            },
        )
        .map_err(|e| anyhow::anyhow!("register libinput: {e}"))?;
    let topology = Rc::new(RefCell::new(true));
    let dirty = topology.clone();
    let udev = UdevBackend::new(session.seat()).context("monitor DRM topology")?;
    event_loop
        .handle()
        .insert_source(udev, move |_, _, _| *dirty.borrow_mut() = true)
        .map_err(|e| anyhow::anyhow!("register udev: {e}"))?;
    let flips = Rc::new(RefCell::new(Vec::new()));
    let mut native: Option<RegisteredOutput> = None;
    let mut recovery = crate::backend::recovery::Recovery::default();
    let cursor = crate::render::CursorBuffers::default();
    let started = Instant::now();
    while state.running {
        event_loop.dispatch(Some(Duration::from_millis(8)), &mut state)?;
        if let Some(vt) = state.pending_vt.take() {
            if session.is_active() {
                if let Err(error) = session.change_vt(i32::from(vt)) {
                    tracing::warn!(vt, %error, "VT switch rejected by session provider");
                }
            }
        }
        for event in changes.borrow_mut().drain(..) {
            match event {
                Event::PauseSession => {
                    input.suspend();
                    if let Some((output, _, _)) = native.as_mut() {
                        output.drm.pause();
                    }
                    state.moving = None;
                    state.finish_resize();
                    state.dismiss_popups();
                    if let Some(keyboard) = state.seat.get_keyboard() {
                        use smithay::{
                            backend::input::KeyState, input::keyboard::FilterResult,
                            utils::SERIAL_COUNTER,
                        };
                        for key in keyboard.pressed_keys() {
                            keyboard.input::<(), _>(
                                &mut state,
                                key,
                                KeyState::Released,
                                SERIAL_COUNTER.next_serial(),
                                started.elapsed().as_millis() as u32,
                                |_, _, _| FilterResult::Forward,
                            );
                        }
                        keyboard.set_focus(&mut state, None, SERIAL_COUNTER.next_serial());
                    }
                    state.suppressed_keys.clear();
                    if let Some(pointer) = state.seat.get_pointer() {
                        use smithay::{
                            backend::input::ButtonState, input::pointer::ButtonEvent,
                            utils::SERIAL_COUNTER,
                        };
                        for button in pressed_buttons.borrow_mut().drain() {
                            pointer.button(
                                &mut state,
                                &ButtonEvent {
                                    button,
                                    state: ButtonState::Released,
                                    serial: SERIAL_COUNTER.next_serial(),
                                    time: started.elapsed().as_millis() as u32,
                                },
                            );
                        }
                        pointer.unset_grab(
                            &mut state,
                            SERIAL_COUNTER.next_serial(),
                            started.elapsed().as_millis() as u32,
                        );
                        pointer.frame(&mut state);
                    }
                }
                Event::ActivateSession => {
                    input
                        .resume()
                        .map_err(|_| anyhow::anyhow!("resume libinput"))?;
                    *topology.borrow_mut() = true;
                    state.restore_focus();
                }
            }
        }
        let external_change = session.is_active() && std::mem::take(&mut *topology.borrow_mut());
        if external_change {
            recovery.reset();
        }
        if session.is_active() && (external_change || recovery.take_due(Instant::now())) {
            detach(&mut native, &mut state);
            flips.borrow_mut().clear();
            let inventory = UdevBackend::new(session.seat())?;
            let mut devices: Vec<_> = inventory.device_list().map(|(_, p)| p.to_owned()).collect();
            devices.sort();
            for device in devices {
                match NativeOutput::open(session.clone(), &device) {
                    Ok((output, notifier)) => {
                        let queue = flips.clone();
                        let token = event_loop
                            .handle()
                            .insert_source(notifier, move |event, metadata, _| {
                                queue.borrow_mut().push((event, metadata.take()))
                            })
                            .map_err(|e| anyhow::anyhow!("register DRM: {e}"))?;
                        let global = output
                            .output
                            .create_global::<CompositorState>(&state.display_handle);
                        state.space.map_output(&output.output, (0, 0));
                        state.attach_output_layers();
                        native = Some((output, token, global));
                        break;
                    }
                    Err(error) => tracing::warn!(?device,%error,"cannot initialize output"),
                }
            }
            if native.is_none() {
                recovery.failed(Instant::now());
                tracing::warn!("No usable output; bounded retries, then wait for hotplug");
            }
        }
        crate::backend::common::dispatch(&mut display, &listener, &mut state, started.elapsed())?;
        if !state.config.allow_ipc {
            ipc = None;
        }
        if let Some(ipc) = ipc.as_mut() {
            ipc.dispatch(&mut state);
        }
        let frame_result = (|| -> Result<()> {
            if session.is_active() {
                if let Some((output, _, _)) = native.as_mut() {
                    for (event, metadata) in flips.borrow_mut().drain(..) {
                        match event {
                            DrmEvent::VBlank(crtc) if crtc == output.surface.crtc() => {
                                output.presented(metadata)?;
                                if state.session_lock.is_locked()
                                    && output.protected_owner == state.session_lock.owner_id()
                                {
                                    state.session_lock.presented();
                                }
                                recovery.reset();
                                crate::render::send_frames(
                                    &state,
                                    &output.output,
                                    started.elapsed(),
                                );
                            }
                            DrmEvent::Error(error) => anyhow::bail!("DRM event: {error}"),
                            _ => {}
                        }
                    }
                    anyhow::ensure!(
                        !output
                            .clock
                            .timed_out(Instant::now(), Duration::from_secs(3)),
                        "DRM page flip timed out"
                    );
                    if output.clock.ready(Instant::now()) && !output.render(&state, &cursor)? {
                        if state.session_lock.is_locked()
                            && output.protected_owner == state.session_lock.owner_id()
                        {
                            state.session_lock.presented();
                        }
                        crate::render::send_frames(&state, &output.output, started.elapsed());
                    }
                }
            }
            Ok(())
        })();
        if let Err(error) = frame_result {
            tracing::warn!(%error, "Native frame failed; releasing output before retry");
            detach(&mut native, &mut state);
            flips.borrow_mut().clear();
            recovery.failed(Instant::now());
        }
        if session.is_active() {
            if let Some((output, _, _)) = native.as_mut() {
                crate::protocols::screencopy::process(
                    &mut state,
                    &mut output.renderer,
                    &output.output,
                );
            }
        }
        display.flush_clients()?;
    }
    // Drop device leases while the libseat notifier still owns the session.
    if let Some((output, token, _)) = native.take() {
        event_loop.handle().remove(token);
        drop(output);
    }
    Ok(())
}

type RegisteredOutput = (
    NativeOutput,
    calloop::RegistrationToken,
    smithay::reexports::wayland_server::backend::GlobalId,
);
fn detach(native: &mut Option<RegisteredOutput>, state: &mut CompositorState) {
    if let Some((output, token, global)) = native.take() {
        state.loop_handle.remove(token);
        state.moving = None;
        state.finish_resize();
        state.dismiss_popups();
        state.detach_output_layers(&output.output);
        state
            .session_lock
            .surfaces
            .retain(|(candidate, _)| candidate != &output.output);
        state.space.unmap_output(&output.output);
        state
            .display_handle
            .remove_global::<CompositorState>(global);
        if let Some(keyboard) = state.seat.get_keyboard() {
            keyboard.set_focus(state, None, smithay::utils::SERIAL_COUNTER.next_serial());
        }
        drop(output);
    }
}
