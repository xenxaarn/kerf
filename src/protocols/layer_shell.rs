//! Single-output layer-shell policy using Smithay's layer arrangement/exclusive zones.
use crate::state::CompositorState;
use smithay::{
    desktop::{layer_map_for_output, LayerSurface as DesktopLayer, WindowSurfaceType},
    reexports::wayland_server::protocol::{wl_output::WlOutput, wl_surface::WlSurface},
    utils::{Logical, Point, SERIAL_COUNTER},
    wayland::{
        compositor::with_states,
        shell::wlr_layer::{
            KeyboardInteractivity, Layer, LayerSurface, LayerSurfaceData, WlrLayerShellHandler,
            WlrLayerShellState,
        },
    },
};
impl WlrLayerShellHandler for CompositorState {
    fn shell_state(&mut self) -> &mut WlrLayerShellState {
        &mut self.layer_shell
    }
    fn new_layer_surface(
        &mut self,
        surface: LayerSurface,
        output: Option<WlOutput>,
        _layer: Layer,
        namespace: String,
    ) {
        if output.is_some() {
            self.output_bound_layers
                .insert(surface.wl_surface().clone());
        }
        self.layers.push(DesktopLayer::new(surface, namespace));
    }
    fn layer_destroyed(&mut self, surface: LayerSurface) {
        self.output_bound_layers.remove(surface.wl_surface());
        if let Some(index) = self
            .layers
            .iter()
            .position(|l| l.layer_surface() == &surface)
        {
            let layer = self.layers.remove(index);
            for output in self.space.outputs() {
                layer_map_for_output(output).unmap_layer(&layer);
            }
            if self
                .seat
                .get_keyboard()
                .and_then(|k| k.current_focus())
                .map(|focus| focus.surface)
                .as_ref()
                == Some(layer.wl_surface())
            {
                self.restore_focus();
            }
        }
    }
    fn new_popup(
        &mut self,
        _parent: LayerSurface,
        popup: smithay::wayland::shell::xdg::PopupSurface,
    ) {
        self.popups.commit(popup.wl_surface());
    }
}
impl CompositorState {
    /// Output-bound panels must recreate themselves; compositor-selected panels
    /// survive unplug and are configured on the replacement output.
    pub fn detach_output_layers(&mut self, output: &smithay::output::Output) {
        let mut map = layer_map_for_output(output);
        for layer in &self.layers {
            map.unmap_layer(layer);
            if self.output_bound_layers.contains(layer.wl_surface()) {
                layer.layer_surface().send_close();
            }
        }
        self.layers
            .retain(|layer| !self.output_bound_layers.contains(layer.wl_surface()));
        self.output_bound_layers.clear();
    }
    pub fn attach_output_layers(&mut self) {
        let surfaces: Vec<_> = self
            .layers
            .iter()
            .map(|layer| layer.wl_surface().clone())
            .collect();
        for surface in surfaces {
            self.layer_commit(&surface);
        }
        self.reflow_expanded();
        self.restore_focus();
    }
    pub fn layer_commit(&mut self, surface: &WlSurface) {
        let Some(layer) = self
            .layers
            .iter()
            .find(|l| l.wl_surface() == surface)
            .cloned()
        else {
            return;
        };
        let Some(output) = self.space.outputs().next().cloned() else {
            return;
        };
        let initial = with_states(surface, |states| {
            states
                .data_map
                .get::<LayerSurfaceData>()
                .and_then(|data| data.lock().ok().map(|data| data.initial_configure_sent))
        })
        .unwrap_or(false);
        let buffered =
            smithay::backend::renderer::utils::with_renderer_surface_state(surface, |s| {
                s.buffer().is_some()
            })
            .unwrap_or(false);
        {
            let mut map = layer_map_for_output(&output);
            if buffered || !initial {
                if let Err(error) = map.map_layer(&layer) {
                    tracing::warn!(%error,"layer mapping failed");
                    return;
                }
                map.arrange();
                if !initial {
                    layer.layer_surface().send_configure();
                }
            } else {
                map.unmap_layer(&layer);
            }
        }
        if buffered
            && matches!(layer.layer(), Layer::Top | Layer::Overlay)
            && layer.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
        {
            self.focus_layer(layer.wl_surface().clone());
        } else if !buffered
            && self
                .seat
                .get_keyboard()
                .and_then(|k| k.current_focus())
                .map(|focus| focus.surface)
                .as_ref()
                == Some(surface)
        {
            self.restore_focus();
        }
    }
    pub fn focus_layer(&mut self, surface: WlSurface) {
        if self.session_lock.is_locked() {
            return;
        }
        let surface = self.exclusive_layer().unwrap_or(surface);
        self.focus_window(None);
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.set_focus(self, Some(surface.into()), SERIAL_COUNTER.next_serial());
        }
    }
    pub fn layer_under_pointer(
        &self,
        upper: bool,
    ) -> Option<(WlSurface, Point<f64, Logical>, bool)> {
        let output = self.space.outputs().next()?;
        let map = layer_map_for_output(output);
        let order = if upper {
            [Layer::Overlay, Layer::Top]
        } else {
            [Layer::Bottom, Layer::Background]
        };
        for kind in order {
            for layer in map.layers_on(kind).rev() {
                let Some(geometry) = map.layer_geometry(layer) else {
                    continue;
                };
                if let Some((surface, offset)) = layer.surface_under(
                    self.pointer_location - geometry.loc.to_f64(),
                    WindowSurfaceType::ALL,
                ) {
                    return Some((
                        surface,
                        (geometry.loc + offset).to_f64(),
                        layer.can_receive_keyboard_focus(),
                    ));
                }
            }
        }
        None
    }
    pub fn exclusive_layer(&self) -> Option<WlSurface> {
        let output = self.space.outputs().next()?;
        let map = layer_map_for_output(output);
        for kind in [Layer::Overlay, Layer::Top] {
            if let Some(layer) = map.layers_on(kind).rev().find(|l| {
                l.cached_state().keyboard_interactivity == KeyboardInteractivity::Exclusive
                    && smithay::backend::renderer::utils::with_renderer_surface_state(
                        l.wl_surface(),
                        |s| s.buffer().is_some(),
                    )
                    .unwrap_or(false)
            }) {
                return Some(layer.wl_surface().clone());
            }
        }
        None
    }
}
smithay::delegate_layer_shell!(CompositorState);
