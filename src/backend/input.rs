//! Backend-independent keyboard/pointer dispatch for nested and direct input.
use crate::state::CompositorState;
use smithay::{
    backend::input::{
        AbsolutePositionEvent, Axis, AxisSource, ButtonState, Event, InputBackend, InputEvent,
        KeyState, KeyboardKeyEvent, PointerAxisEvent, PointerButtonEvent, PointerMotionEvent,
    },
    input::{
        keyboard::FilterResult,
        pointer::{AxisFrame, ButtonEvent, MotionEvent},
    },
    utils::{Logical, Point, Serial, Size, SERIAL_COUNTER},
};

pub fn process<B: InputBackend>(
    state: &mut CompositorState,
    event: InputEvent<B>,
    size: Size<i32, Logical>,
) {
    if state.session_lock.is_locked() {
        state.enforce_lock_focus();
    }
    let serial = SERIAL_COUNTER.next_serial();
    match event {
        InputEvent::Keyboard { event } => {
            let Some(keyboard) = state.seat.get_keyboard() else {
                return;
            };
            let code = event.key_code();
            let pressed = event.state() == KeyState::Pressed;
            let action = keyboard
                .input(
                    state,
                    code,
                    event.state(),
                    serial,
                    event.time_msec(),
                    |state, modifiers, key| {
                        if !pressed && state.suppressed_keys.remove(&code) {
                            return FilterResult::Intercept(None);
                        }
                        if pressed && state.suppressed_keys.contains(&code) {
                            return FilterResult::Intercept(None);
                        }
                        if pressed {
                            let mask = u8::from(modifiers.logo)
                                | (u8::from(modifiers.shift) << 1)
                                | (u8::from(modifiers.ctrl) << 2)
                                | (u8::from(modifiers.alt) << 3);
                            let raw = key.raw_syms();
                            let symbol = crate::bindings::normalized(
                                raw.first()
                                    .copied()
                                    .unwrap_or_else(|| key.modified_sym())
                                    .raw(),
                            );
                            let action = state
                                .bindings
                                .get(&crate::bindings::Chord {
                                    modifiers: mask,
                                    symbol,
                                })
                                .copied();
                            if state.session_lock.is_locked()
                                && !matches!(action, Some(crate::bindings::Action::SwitchVt(_)))
                            {
                                return FilterResult::Forward;
                            }
                            if let Some(action) = action {
                                if matches!(action, crate::bindings::Action::SwitchVt(_))
                                    && !state.native_session
                                {
                                    return FilterResult::Forward;
                                }
                                state.suppressed_keys.insert(code);
                                return FilterResult::Intercept(Some(action));
                            }
                        }
                        FilterResult::Forward
                    },
                )
                .flatten();
            if pressed {
                state.last_input = keyboard
                    .current_focus()
                    .map(|focus| (serial, focus.surface));
            }
            if let Some(action) = action {
                state.execute_action(action);
            }
        }
        InputEvent::PointerMotionAbsolute { event } => {
            dispatch_motion(
                state,
                event.position_transformed(size),
                size,
                serial,
                event.time_msec(),
            );
        }
        InputEvent::PointerMotion { event } => {
            dispatch_motion(
                state,
                state.pointer_location + event.delta(),
                size,
                serial,
                event.time_msec(),
            );
        }
        InputEvent::PointerButton { event } => {
            let Some(pointer) = state.seat.get_pointer() else {
                return;
            };
            if event.state() == ButtonState::Pressed
                && !pointer.is_grabbed()
                && !state.session_lock.is_locked()
            {
                let layer = state.layer_under_pointer(true).or_else(|| {
                    if state.space.element_under(state.pointer_location).is_none() {
                        state.layer_under_pointer(false)
                    } else {
                        None
                    }
                });
                let window = if layer.is_none() {
                    state
                        .space
                        .element_under(state.pointer_location)
                        .map(|(w, _)| w.clone())
                } else {
                    None
                };
                if let Some((surface, _, focusable)) = layer {
                    if focusable {
                        state.focus_layer(surface);
                    }
                } else {
                    state.focus_window(window.clone());
                }
                let logo = state
                    .seat
                    .get_keyboard()
                    .is_some_and(|k| k.modifier_state().logo);
                if logo && event.button_code() == 0x110 {
                    if let Some(window) = window.clone() {
                        state.begin_move(window);
                    }
                }
                if logo && event.button_code() == 0x111 {
                    if let Some(window) = window {
                        state.begin_resize(window,state.pointer_location,smithay::reexports::wayland_protocols::xdg::shell::server::xdg_toplevel::ResizeEdge::BottomRight);
                    }
                }
            }
            pointer.button(
                state,
                &ButtonEvent {
                    button: event.button_code(),
                    state: event.state(),
                    serial,
                    time: event.time_msec(),
                },
            );
            if event.state() == ButtonState::Released {
                state.moving = None;
                state.finish_resize();
            }
            if event.state() == ButtonState::Pressed {
                state.last_input = pointer.current_focus().map(|surface| (serial, surface));
            }
            pointer.frame(state);
        }
        InputEvent::PointerAxis { event } => {
            let Some(pointer) = state.seat.get_pointer() else {
                return;
            };
            let mut frame = AxisFrame::new(event.time_msec()).source(event.source());
            for axis in [Axis::Horizontal, Axis::Vertical] {
                let value = event
                    .amount(axis)
                    .unwrap_or_else(|| event.amount_v120(axis).unwrap_or(0.0) * 15.0 / 120.0);
                frame = frame.value(axis, value);
                if let Some(v120) = event.amount_v120(axis) {
                    frame = frame.v120(axis, v120 as i32);
                }
                if value == 0.0 && event.source() == AxisSource::Finger {
                    frame = frame.stop(axis);
                }
            }
            pointer.axis(state, frame);
            pointer.frame(state);
        }
        _ => {}
    }
}

/// Single-output pointer bounds; reject non-finite backend coordinates safely.
pub fn constrain_position(
    position: Point<f64, Logical>,
    size: Size<i32, Logical>,
) -> Point<f64, Logical> {
    fn axis(value: f64, extent: i32) -> f64 {
        if !value.is_finite() {
            return 0.0;
        }
        value.clamp(0.0, f64::from(extent.max(1) - 1))
    }
    (axis(position.x, size.w), axis(position.y, size.h)).into()
}
fn dispatch_motion(
    state: &mut CompositorState,
    position: Point<f64, Logical>,
    size: Size<i32, Logical>,
    serial: Serial,
    time: u32,
) {
    state.pointer_location = constrain_position(position, size);
    state.update_resize();
    if let Some((window, offset)) = state.moving.clone() {
        let location = (state.pointer_location - offset).to_i32_round();
        #[cfg(feature = "xwayland")]
        if let Some(x11) = window.x11_surface() {
            let mut geometry = x11.geometry();
            geometry.loc = location;
            if let Err(error) = x11.configure(geometry) {
                tracing::warn!(%error,"X11 move configure failed");
            }
        }
        state.space.map_element(window, location, false);
    }
    if let Some(pointer) = state.seat.get_pointer() {
        let focus = if state.moving.is_some() || state.resizing.as_ref().is_some_and(|r| r.active) {
            None
        } else {
            state.surface_under_pointer()
        };
        pointer.motion(
            state,
            focus,
            &MotionEvent {
                location: state.pointer_location,
                serial,
                time,
            },
        );
        pointer.frame(state);
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn relative_motion_stays_inside_output() {
        let start: Point<f64, Logical> = (10.0, 20.0).into();
        let delta: Point<f64, Logical> = (-50.0, 1000.0).into();
        assert_eq!(
            constrain_position(start + delta, (800, 600).into()),
            (0.0, 599.0).into()
        );
        assert_eq!(
            constrain_position((1.0, 2.0).into(), (0, 0).into()),
            (0.0, 0.0).into()
        );
    }
    #[test]
    fn invalid_coordinates_are_neutralized() {
        assert_eq!(
            constrain_position((f64::NAN, f64::INFINITY).into(), (800, 600).into()),
            (0.0, 0.0).into()
        );
        assert_eq!(
            constrain_position((0.25, 0.75).into(), (800, 600).into()),
            (0.25, 0.75).into()
        );
    }
    #[cfg(feature = "udev")]
    #[test]
    fn libinput_dispatch_is_type_checked() {
        let _dispatch: fn(
            &mut CompositorState,
            InputEvent<smithay::backend::libinput::LibinputInputBackend>,
            Size<i32, Logical>,
        ) = process;
    }
}
