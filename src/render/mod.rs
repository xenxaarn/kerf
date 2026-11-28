//! Shared scene overlays and frame callbacks; backend code owns presentation.
use crate::state::CompositorState;
use smithay::{
    backend::renderer::{
        element::{
            solid::{SolidColorBuffer, SolidColorRenderElement},
            surface::{render_elements_from_surface_tree, WaylandSurfaceRenderElement},
            Kind,
        },
        gles::GlesRenderer,
    },
    input::pointer::{CursorImageStatus, CursorImageSurfaceData},
    output::Output,
    reexports::wayland_server::Resource,
    wayland::compositor::with_states,
};
use std::time::Duration;
smithay::backend::renderer::element::render_elements! {
    pub Overlay<=GlesRenderer>;
    Surface=WaylandSurfaceRenderElement<GlesRenderer>,
    Solid=SolidColorRenderElement,
}
/// Stable IDs let damage tracking account for native fallback cursor movement.
pub struct CursorBuffers {
    border: SolidColorBuffer,
    fill: SolidColorBuffer,
}
impl Default for CursorBuffers {
    fn default() -> Self {
        Self {
            border: SolidColorBuffer::new((10, 18), [0.0, 0.0, 0.0, 1.0]),
            fill: SolidColorBuffer::new((6, 14), [1.0, 1.0, 1.0, 1.0]),
        }
    }
}
pub fn overlays(
    state: &CompositorState,
    renderer: &mut GlesRenderer,
    fallback: Option<&CursorBuffers>,
) -> Vec<Overlay> {
    if state.session_lock.is_locked() {
        return Vec::new();
    }
    let mut elements = Vec::new();
    let location = state.pointer_location.to_i32_round().to_physical(1);
    match &state.cursor {
        CursorImageStatus::Surface(surface) if surface.is_alive() => {
            let hotspot = with_states(surface, |states| {
                states
                    .data_map
                    .get::<CursorImageSurfaceData>()
                    .and_then(|data| data.lock().ok().map(|data| data.hotspot))
            })
            .unwrap_or_default();
            elements.extend(render_elements_from_surface_tree::<_, Overlay>(
                renderer,
                surface,
                (state.pointer_location - hotspot.to_f64())
                    .to_i32_round()
                    .to_physical(1),
                1.0,
                1.0,
                Kind::Cursor,
            ));
        }
        CursorImageStatus::Named(_) => {
            if let Some(cursor) = fallback {
                elements.push(
                    SolidColorRenderElement::from_buffer(
                        &cursor.fill,
                        (location.x + 2, location.y + 2),
                        1.0,
                        1.0,
                        Kind::Cursor,
                    )
                    .into(),
                );
                elements.push(
                    SolidColorRenderElement::from_buffer(
                        &cursor.border,
                        location,
                        1.0,
                        1.0,
                        Kind::Cursor,
                    )
                    .into(),
                );
            }
        }
        _ => {}
    }
    if let Some(surface) = state.drag_icon.as_ref().filter(|s| s.is_alive()) {
        elements.extend(render_elements_from_surface_tree::<_, Overlay>(
            renderer,
            surface,
            location,
            1.0,
            1.0,
            Kind::Unspecified,
        ));
    }
    elements
}
pub fn send_frames(state: &CompositorState, output: &Output, elapsed: Duration) {
    if state.session_lock.is_locked() {
        if let Some(surface) = state.session_lock.surface(output) {
            smithay::desktop::utils::send_frames_surface_tree(
                &surface,
                output,
                elapsed,
                Some(Duration::ZERO),
                |_, _| Some(output.clone()),
            );
        }
        return;
    }
    for surface in state.drag_icon.iter().chain(match &state.cursor {
        CursorImageStatus::Surface(s) => Some(s),
        _ => None,
    }) {
        smithay::desktop::utils::send_frames_surface_tree(
            surface,
            output,
            elapsed,
            Some(Duration::ZERO),
            |_, _| Some(output.clone()),
        );
    }
    for window in state.space.elements() {
        window.send_frame(output, elapsed, Some(Duration::ZERO), |_, _| {
            Some(output.clone())
        });
    }
    for layer in smithay::desktop::layer_map_for_output(output).layers() {
        layer.send_frame(output, elapsed, Some(Duration::ZERO), |_, _| {
            Some(output.clone())
        });
    }
}

pub mod schedule;

pub mod presentation;

pub fn locked_elements(
    state: &CompositorState,
    output: &Output,
    renderer: &mut GlesRenderer,
) -> Vec<Overlay> {
    state
        .session_lock
        .surface(output)
        .map(|surface| {
            render_elements_from_surface_tree::<_, Overlay>(
                renderer,
                &surface,
                (0, 0),
                1.0,
                1.0,
                Kind::Unspecified,
            )
        })
        .unwrap_or_default()
}
