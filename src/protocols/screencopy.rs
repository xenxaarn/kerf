//! Opt-in wlroots screencopy v1: bounded SHM readback, no DMA-BUF promises.
mod shm;
use crate::state::CompositorState;
use smithay::{
    backend::{
        allocator::Fourcc,
        renderer::{
            damage::OutputDamageTracker,
            gles::{GlesRenderbuffer, GlesRenderer},
            Bind, ExportMem, Offscreen, TextureMapping,
        },
    },
    desktop::space,
    output::Output,
    reexports::{
        wayland_protocols_wlr::screencopy::v1::server::{
            zwlr_screencopy_frame_v1 as frame, zwlr_screencopy_manager_v1 as manager,
        },
        wayland_server::{
            protocol::{wl_buffer::WlBuffer, wl_shm},
            Client, DataInit, Dispatch, DisplayHandle, GlobalDispatch, New, Resource,
        },
    },
    utils::{Buffer, Rectangle},
};
use std::sync::atomic::{AtomicBool, Ordering};
#[derive(Default)]
pub struct CaptureState {
    pub enabled: bool,
    jobs: Vec<Job>,
}
struct Job {
    frame: frame::ZwlrScreencopyFrameV1,
    buffer: WlBuffer,
}
pub struct FrameData {
    output: Option<Output>,
    region: Rectangle<i32, Buffer>,
    cursor: bool,
    used: AtomicBool,
}
pub fn register(state: &mut CompositorState, enabled: bool) {
    state.screencopy.enabled = enabled;
    if enabled {
        state
            .display_handle
            .create_global::<CompositorState, manager::ZwlrScreencopyManagerV1, _>(1, ());
    }
}
impl GlobalDispatch<manager::ZwlrScreencopyManagerV1, ()> for CompositorState {
    fn bind(
        _: &mut Self,
        _: &DisplayHandle,
        _: &Client,
        resource: New<manager::ZwlrScreencopyManagerV1>,
        _: &(),
        init: &mut DataInit<'_, Self>,
    ) {
        init.init(resource, ());
    }
}
impl Dispatch<manager::ZwlrScreencopyManagerV1, ()> for CompositorState {
    fn request(
        state: &mut Self,
        _: &Client,
        _: &manager::ZwlrScreencopyManagerV1,
        request: manager::Request,
        _: &(),
        _: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let (resource, output, cursor, region) = match request {
            manager::Request::CaptureOutput {
                frame,
                output,
                overlay_cursor,
            } => (frame, output, overlay_cursor, None),
            manager::Request::CaptureOutputRegion {
                frame,
                output,
                overlay_cursor,
                x,
                y,
                width,
                height,
            } => (frame, output, overlay_cursor, Some((x, y, width, height))),
            _ => return,
        };
        let output = state
            .space
            .outputs()
            .find(|candidate| candidate.owns(&output))
            .cloned();
        let bounds = output
            .as_ref()
            .and_then(|o| o.current_mode())
            .and_then(|mode| clip_region(mode.size.w, mode.size.h, region));
        let data = FrameData {
            output,
            region: bounds.unwrap_or_default(),
            cursor: cursor != 0,
            used: AtomicBool::new(false),
        };
        let resource = init.init(resource, data);
        if state.session_lock.is_locked() || !state.screencopy.enabled || bounds.is_none() {
            resource.failed();
            return;
        }
        if let Some(bounds) = bounds {
            resource.buffer(
                wl_shm::Format::Xrgb8888,
                bounds.size.w as u32,
                bounds.size.h as u32,
                (bounds.size.w * 4) as u32,
            );
        }
    }
}
impl Dispatch<frame::ZwlrScreencopyFrameV1, FrameData> for CompositorState {
    fn request(
        state: &mut Self,
        _: &Client,
        resource: &frame::ZwlrScreencopyFrameV1,
        request: frame::Request,
        data: &FrameData,
        _: &DisplayHandle,
        _: &mut DataInit<'_, Self>,
    ) {
        if let frame::Request::Copy { buffer } = request {
            if data.used.swap(true, Ordering::Relaxed) {
                resource.post_error(frame::Error::AlreadyUsed, "frame copied twice");
                return;
            }
            if state.session_lock.is_locked()
                || !state.screencopy.enabled
                || data.region.size.w <= 0
                || state.screencopy.jobs.len() >= 8
            {
                resource.failed();
                return;
            }
            if !shm::compatible(&buffer, data.region.size.w, data.region.size.h) {
                resource.post_error(
                    frame::Error::InvalidBuffer,
                    "capture requires the announced packed XRGB8888 SHM buffer",
                );
                return;
            }
            state.screencopy.jobs.push(Job {
                frame: resource.clone(),
                buffer,
            });
        }
    }
}
pub fn clip_region(
    width: i32,
    height: i32,
    region: Option<(i32, i32, i32, i32)>,
) -> Option<Rectangle<i32, Buffer>> {
    if width <= 0 || height <= 0 {
        return None;
    }
    let (x, y, w, h) = region.unwrap_or((0, 0, width, height));
    if w <= 0 || h <= 0 {
        return None;
    }
    let left = i64::from(x).max(0);
    let top = i64::from(y).max(0);
    let right = (i64::from(x) + i64::from(w)).min(i64::from(width));
    let bottom = (i64::from(y) + i64::from(h)).min(i64::from(height));
    if right <= left || bottom <= top || (right - left) * (bottom - top) > 16 * 1024 * 1024 {
        return None;
    }
    Some(Rectangle::new(
        (left as i32, top as i32).into(),
        ((right - left) as i32, (bottom - top) as i32).into(),
    ))
}
/// Read back a separately rendered scene, so excluding the cursor is genuine.
pub fn process(state: &mut CompositorState, renderer: &mut GlesRenderer, output: &Output) {
    // Readback can stall the GPU: service at most one of eight queued jobs per tick.
    let count = state.screencopy.jobs.len().min(1);
    let jobs: Vec<_> = state.screencopy.jobs.drain(..count).collect();
    for job in jobs {
        if !job.frame.is_alive() {
            continue;
        }
        let result = (|| -> anyhow::Result<()> {
            let data = job
                .frame
                .data::<FrameData>()
                .ok_or_else(|| anyhow::anyhow!("missing frame data"))?;
            anyhow::ensure!(
                !state.session_lock.is_locked()
                    && state.screencopy.enabled
                    && data.output.as_ref() == Some(output)
                    && job.buffer.is_alive(),
                "capture unavailable"
            );
            let mode = output
                .current_mode()
                .ok_or_else(|| anyhow::anyhow!("output has no mode"))?;
            anyhow::ensure!(
                clip_region(mode.size.w, mode.size.h, None).is_some(),
                "output exceeds capture budget"
            );
            let mut target: GlesRenderbuffer =
                renderer.create_buffer(Fourcc::Xrgb8888, (mode.size.w, mode.size.h).into())?;
            let mut fb = renderer.bind(&mut target)?;
            let cursor = crate::render::CursorBuffers::default();
            let overlays = if data.cursor {
                crate::render::overlays(state, renderer, Some(&cursor))
            } else {
                Vec::new()
            };
            let mut tracker =
                OutputDamageTracker::new(mode.size, 1.0, smithay::utils::Transform::Normal);
            space::render_output(
                output,
                renderer,
                &mut fb,
                1.0,
                0,
                [&state.space],
                &overlays,
                &mut tracker,
                state.config.background,
            )?;
            let mapping = renderer.copy_framebuffer(&fb, data.region, Fourcc::Xrgb8888)?;
            let flipped = mapping.flipped();
            let bytes = renderer.map_texture(&mapping)?;
            anyhow::ensure!(
                shm::write(&job.buffer, data.region.size.w, data.region.size.h, bytes),
                "invalid capture buffer"
            );
            job.frame.flags(if flipped {
                frame::Flags::YInvert
            } else {
                frame::Flags::empty()
            });
            let now: std::time::Duration =
                smithay::utils::Clock::<smithay::utils::Monotonic>::new()
                    .now()
                    .into();
            job.frame.ready(
                (now.as_secs() >> 32) as u32,
                now.as_secs() as u32,
                now.subsec_nanos(),
            );
            Ok(())
        })();
        if let Err(error) = result {
            tracing::debug!(%error,"screencopy failed");
            job.frame.failed();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn clipping_is_bounded() {
        assert_eq!(
            clip_region(100, 100, Some((-5, 10, 20, 30)))
                .map(|r| (r.loc.x, r.loc.y, r.size.w, r.size.h)),
            Some((0, 10, 15, 30))
        );
        assert!(clip_region(100, 100, Some((i32::MAX, 0, i32::MAX, 10))).is_none());
        assert!(clip_region(i32::MAX, i32::MAX, None).is_none());
        assert!(clip_region(100, 100, Some((0, 0, 0, 10))).is_none());
    }
}
