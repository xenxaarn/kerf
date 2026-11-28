//! Capture feedback for actually visible surfaces, before their frame callbacks.
use crate::state::CompositorState;
use smithay::{
    backend::renderer::element::RenderElementStates,
    desktop::utils::{take_presentation_feedback_surface_tree, OutputPresentationFeedback},
    output::Output,
    reexports::{
        wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind,
        wayland_server::protocol::wl_surface::WlSurface,
    },
    wayland::compositor::SurfaceData,
};
smithay::delegate_presentation!(CompositorState);
pub fn collect(
    state: &CompositorState,
    output: &Output,
    states: &RenderElementStates,
) -> OutputPresentationFeedback {
    let mut feedback = OutputPresentationFeedback::new(output);
    let primary = |surface: &WlSurface, _: &SurfaceData| {
        states
            .element_render_state(surface)
            .filter(|state| state.visible_area > 0)
            .map(|_| output.clone())
    };
    let flags = |_: &WlSurface, _: &SurfaceData| Kind::empty();
    for window in state.space.elements() {
        window.take_presentation_feedback(&mut feedback, primary, flags);
    }
    for layer in smithay::desktop::layer_map_for_output(output).layers() {
        layer.take_presentation_feedback(&mut feedback, primary, flags);
    }
    for surface in state.drag_icon.iter().chain(match &state.cursor {
        smithay::input::pointer::CursorImageStatus::Surface(surface) => Some(surface),
        _ => None,
    }) {
        take_presentation_feedback_surface_tree(surface, &mut feedback, primary, flags);
    }
    feedback
}
