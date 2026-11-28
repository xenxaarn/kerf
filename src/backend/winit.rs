//! Nested GLES output and the calloop-driven host event loop.
use crate::state::CompositorState;
use anyhow::{Context, Result};
use smithay::{
    backend::{
        renderer::{damage::OutputDamageTracker, gles::GlesRenderer},
        winit::{self, WinitEvent},
    },
    desktop::space,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::wayland_server::Display,
    utils::Transform,
    wayland::output::OutputHandler,
};
use std::time::{Duration, Instant};
impl OutputHandler for CompositorState {}
smithay::delegate_output!(CompositorState);

pub fn run(socket: Option<&str>) -> Result<()> {
    run_with_config(socket, crate::config::Config::default())
}

pub fn run_with_config(socket: Option<&str>, config: crate::config::Config) -> Result<()> {
    run_with_source(socket, config, None)
}
pub fn run_with_source(
    socket: Option<&str>,
    config: crate::config::Config,
    config_path: Option<std::path::PathBuf>,
) -> Result<()> {
    config.validate()?;
    anyhow::ensure!(
        std::env::var_os("DISPLAY").is_some() || std::env::var_os("WAYLAND_DISPLAY").is_some(),
        "Kerf needs a host X11 or Wayland desktop (DISPLAY or WAYLAND_DISPLAY)"
    );
    let mut event_loop = calloop::EventLoop::<CompositorState>::try_new()?;
    let mut display = Display::<CompositorState>::new().context("create Wayland display")?;
    let mut state = CompositorState::new(display.handle(), event_loop.handle())?;
    state.bindings = config.compiled_bindings()?;
    state.config = config;
    state.config_path = config_path;
    let capture = state.config.allow_screencopy;
    crate::protocols::screencopy::register(&mut state, capture);
    let (mut backend, host_events) = winit::init::<GlesRenderer>()
        .map_err(|error| anyhow::anyhow!("initialize nested winit/GLES backend: {error}"))?;
    backend.window().set_title("Kerf");
    let listener = super::common::bind_socket(&mut state, socket)?;
    let mut ipc = if state.config.allow_ipc {
        Some(crate::ipc::Server::bind(&state.socket_name)?)
    } else {
        None
    };
    let output = Output::new(
        "kerf-winit".into(),
        PhysicalProperties {
            size: (0, 0).into(),
            subpixel: Subpixel::Unknown,
            make: "Kerf".into(),
            model: "Nested".into(),
        },
    );
    output.create_global::<CompositorState>(&state.display_handle);
    let mode = Mode {
        size: backend.window_size(),
        refresh: 60_000,
    };
    output.change_current_state(
        Some(mode),
        Some(Transform::Flipped180),
        None,
        Some((0, 0).into()),
    );
    output.set_preferred(mode);
    state.space.map_output(&output, (0, 0));
    let host_output = output.clone();
    state
        .loop_handle
        .insert_source(host_events, move |event, _, state| match event {
            WinitEvent::CloseRequested => state.running = false,
            WinitEvent::Resized { size, .. } => {
                if size.w > 0 && size.h > 0 {
                    let mode = Mode {
                        size,
                        refresh: 60_000,
                    };
                    host_output.change_current_state(Some(mode), None, None, None);
                    host_output.set_preferred(mode);
                    state.space.map_output(&host_output, (0, 0));
                    smithay::desktop::layer_map_for_output(&host_output).arrange();
                    state.session_lock.configure(&host_output);
                }
            }
            WinitEvent::Input(event) => {
                if let Some(mode) = host_output.current_mode() {
                    super::input::process(state, event, mode.size.to_logical(1));
                }
            }
            WinitEvent::Focus(true) => state.restore_focus(),
            WinitEvent::Focus(false) => {
                state.moving = None;
                state.finish_resize();
                state.dismiss_popups();
                if let Some(keyboard) = state.seat.get_keyboard() {
                    keyboard.set_focus(state, None, smithay::utils::SERIAL_COUNTER.next_serial());
                }
            }
            _ => {}
        })
        .map_err(|error| anyhow::anyhow!("register winit event source: {error}"))?;
    let mut tracker = OutputDamageTracker::from_output(&output);
    let started = Instant::now();
    while state.running {
        event_loop.dispatch(Some(Duration::from_millis(16)), &mut state)?;
        if !state.running {
            break;
        }
        super::common::dispatch(&mut display, &listener, &mut state, started.elapsed())?;
        if !state.config.allow_ipc {
            ipc = None;
        }
        if let Some(ipc) = ipc.as_mut() {
            ipc.dispatch(&mut state);
        }
        let size = backend.window_size();
        if size.w <= 0 || size.h <= 0 {
            display.flush_clients()?;
            continue;
        }
        use smithay::input::pointer::CursorImageStatus;
        backend
            .window()
            .set_cursor_visible(matches!(&state.cursor, CursorImageStatus::Named(_)));
        crate::protocols::screencopy::process(&mut state, backend.renderer(), &output);
        let age = backend.buffer_age().unwrap_or(0);
        let damage = {
            let (renderer, mut framebuffer) = backend.bind().context("bind GLES framebuffer")?;
            let locked = state.session_lock.is_locked();
            let custom = if locked {
                crate::render::locked_elements(&state, &output, renderer)
            } else {
                crate::render::overlays(&state, renderer, None)
            };
            let result = if locked {
                tracker.render_output(
                    renderer,
                    &mut framebuffer,
                    age,
                    &custom,
                    [0.0, 0.0, 0.0, 1.0],
                )
            } else {
                space::render_output::<_, crate::render::Overlay, _, _>(
                    &output,
                    renderer,
                    &mut framebuffer,
                    1.0,
                    age,
                    [&state.space],
                    &custom,
                    &mut tracker,
                    state.config.background,
                )
            }
            .context("render nested output")?;
            result.damage.cloned()
        };
        crate::render::send_frames(&state, &output, started.elapsed());
        display.flush_clients().context("flush Wayland clients")?;
        if let Some(damage) = damage {
            backend
                .submit(Some(&damage))
                .context("submit nested frame")?;
        }
        if state.session_lock.is_locked() {
            state.session_lock.presented();
        }
    }
    tracing::info!("Kerf stopped cleanly");
    Ok(())
}
