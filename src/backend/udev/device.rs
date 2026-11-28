//! Ownership-safe DRM/GBM output. Resource fields drop before the session lease.
use crate::state::CompositorState;
use anyhow::{Context, Result};
use smithay::{
    backend::{
        allocator::{
            gbm::{GbmAllocator, GbmBufferFlags, GbmDevice},
            Fourcc,
        },
        drm::{DrmDevice, DrmDeviceFd, DrmDeviceNotifier, GbmBufferedSurface},
        renderer::{damage::OutputDamageTracker, gles::GlesRenderer, Bind},
        session::{libseat::LibSeatSession, Session},
    },
    desktop::space,
    output::{Mode, Output, PhysicalProperties, Subpixel},
    reexports::{
        drm::control::{connector, Device as ControlDevice, ModeTypeFlags},
        rustix::fs::OFlags,
    },
    utils::{DeviceFd, Transform},
};
use std::{os::fd::OwnedFd, path::Path, time::Instant};

/// Keep libseat's original descriptor until every graphics duplicate is gone.
pub struct SessionDevice<S: Session> {
    session: S,
    fd: Option<OwnedFd>,
}
impl<S: Session> SessionDevice<S> {
    pub fn open(mut session: S, path: &Path) -> Result<Self> {
        let fd = session
            .open(path, OFlags::RDWR | OFlags::CLOEXEC | OFlags::NONBLOCK)
            .map_err(|e| anyhow::anyhow!("session open {}: {e:?}", path.display()))?;
        Ok(Self {
            session,
            fd: Some(fd),
        })
    }
    pub fn duplicate(&self) -> Result<OwnedFd> {
        self.fd
            .as_ref()
            .context("session device already closed")?
            .try_clone()
            .context("duplicate session device")
    }
}
impl<S: Session> Drop for SessionDevice<S> {
    fn drop(&mut self) {
        if let Some(fd) = self.fd.take() {
            if let Err(error) = self.session.close(fd) {
                tracing::warn!(?error, "session device close failed");
            }
        }
    }
}

pub struct NativeOutput {
    // Declaration order is intentional: release buffers/GL before DRM and lease.
    pub surface: GbmBufferedSurface<GbmAllocator<DrmDeviceFd>, ()>,
    pub renderer: GlesRenderer,
    pub tracker: OutputDamageTracker,
    pub output: Output,
    pub drm: DrmDevice,
    pub clock: crate::render::schedule::FrameClock,
    pub protected_owner: Option<smithay::reexports::wayland_server::backend::ObjectId>,
    feedback: Option<smithay::desktop::utils::OutputPresentationFeedback>,
    _lease: SessionDevice<LibSeatSession>,
}
impl NativeOutput {
    pub fn open(session: LibSeatSession, path: &Path) -> Result<(Self, DrmDeviceNotifier)> {
        let lease = SessionDevice::open(session, path)?;
        let fd = DrmDeviceFd::new(DeviceFd::from(lease.duplicate()?));
        let (mut drm, notifier) =
            DrmDevice::new(fd.clone(), true).context("initialize DRM device")?;
        let gbm = GbmDevice::new(fd.clone()).context("initialize GBM")?;
        let renderer = super::graphics::create_renderer(&gbm)?;
        let resources = fd.resource_handles().context("enumerate DRM resources")?;
        for connector_handle in resources.connectors() {
            let connector = fd
                .get_connector(*connector_handle, true)
                .context("query connector")?;
            if connector.state() != connector::State::Connected {
                continue;
            }
            let mut modes = connector.modes().to_vec();
            modes.sort_by_key(|mode| !mode.mode_type().contains(ModeTypeFlags::PREFERRED));
            for encoder_handle in connector.encoders() {
                let encoder = fd.get_encoder(*encoder_handle).context("query encoder")?;
                for crtc in resources.filter_crtcs(encoder.possible_crtcs()) {
                    for mode in &modes {
                        let surface = match drm.create_surface(crtc, *mode, &[*connector_handle]) {
                            Ok(surface) => surface,
                            Err(error) => {
                                tracing::debug!(%error,"reject DRM mode/CRTC");
                                continue;
                            }
                        };
                        let allocator = GbmAllocator::new(
                            gbm.clone(),
                            GbmBufferFlags::RENDERING | GbmBufferFlags::SCANOUT,
                        );
                        let surface = match GbmBufferedSurface::new(
                            surface,
                            allocator,
                            &[Fourcc::Argb8888, Fourcc::Xrgb8888],
                            renderer
                                .egl_context()
                                .dmabuf_render_formats()
                                .iter()
                                .copied(),
                        ) {
                            Ok(surface) => surface,
                            Err(error) => {
                                tracing::debug!(%error,"reject scanout format");
                                continue;
                            }
                        };
                        let refresh = mode
                            .vrefresh()
                            .max(1)
                            .saturating_mul(1000)
                            .min(i32::MAX as u32) as i32;
                        let output = Output::new(
                            format!(
                                "{}-{}",
                                connector.interface().as_str(),
                                connector.interface_id()
                            ),
                            PhysicalProperties {
                                size: connector
                                    .size()
                                    .map(|(w, h)| {
                                        (
                                            w.min(i32::MAX as u32) as i32,
                                            h.min(i32::MAX as u32) as i32,
                                        )
                                    })
                                    .unwrap_or((0, 0))
                                    .into(),
                                subpixel: Subpixel::Unknown,
                                make: "Kerf".into(),
                                model: "DRM".into(),
                            },
                        );
                        let (width, height) = mode.size();
                        let mode = Mode {
                            size: (i32::from(width), i32::from(height)).into(),
                            refresh,
                        };
                        output.change_current_state(
                            Some(mode),
                            Some(Transform::Normal),
                            None,
                            Some((0, 0).into()),
                        );
                        output.set_preferred(mode);
                        let tracker = OutputDamageTracker::from_output(&output);
                        return Ok((
                            Self {
                                surface,
                                renderer,
                                tracker,
                                output,
                                drm,
                                feedback: None,
                                protected_owner: None,
                                clock: crate::render::schedule::FrameClock::new(
                                    refresh,
                                    Instant::now(),
                                ),
                                _lease: lease,
                            },
                            notifier,
                        ));
                    }
                }
            }
        }
        anyhow::bail!(
            "no connected connector with compatible mode/CRTC/GBM format on {}",
            path.display()
        )
    }
    /// Queue at most one frame; ownership is released only on the matching vblank.
    pub fn render(
        &mut self,
        state: &CompositorState,
        cursor: &crate::render::CursorBuffers,
    ) -> Result<bool> {
        let (mut buffer, age) = self
            .surface
            .next_buffer()
            .context("acquire scanout buffer")?;
        let mut framebuffer = self
            .renderer
            .bind(&mut buffer)
            .context("bind scanout framebuffer")?;
        let locked = state.session_lock.is_locked();
        let age = if locked && self.protected_owner != state.session_lock.owner_id() {
            0
        } else {
            age
        };
        let overlays = if locked {
            crate::render::locked_elements(state, &self.output, &mut self.renderer)
        } else {
            crate::render::overlays(state, &mut self.renderer, Some(cursor))
        };
        let result = if locked {
            self.tracker.render_output(
                &mut self.renderer,
                &mut framebuffer,
                usize::from(age),
                &overlays,
                [0.0, 0.0, 0.0, 1.0],
            )
        } else {
            space::render_output(
                &self.output,
                &mut self.renderer,
                &mut framebuffer,
                1.0,
                usize::from(age),
                [&state.space],
                &overlays,
                &mut self.tracker,
                state.config.background,
            )
        }
        .context("render DRM output")?;
        let feedback = crate::render::presentation::collect(state, &self.output, &result.states);
        let damage = result.damage.cloned();
        let sync = result.sync.clone();
        drop(framebuffer);
        if let Some(damage) = damage {
            self.surface
                .queue_buffer(Some(sync), Some(damage), ())
                .context("queue DRM page flip")?;
            self.feedback = Some(feedback);
            self.protected_owner = if locked {
                state.session_lock.owner_id()
            } else {
                None
            };
            self.clock.rendered(Instant::now(), true);
            Ok(true)
        } else {
            self.clock.rendered(Instant::now(), false);
            Ok(false)
        }
    }
    pub fn presented(
        &mut self,
        metadata: Option<smithay::backend::drm::DrmEventMetadata>,
    ) -> Result<()> {
        self.surface
            .frame_submitted()
            .context("complete DRM page flip")?;
        self.clock.presented();
        if let Some(mut feedback) = self.feedback.take() {
            use smithay::{backend::drm::DrmEventTime, utils::{Clock, Monotonic, Time}, wayland::presentation::Refresh, reexports::wayland_protocols::wp::presentation_time::server::wp_presentation_feedback::Kind};
            let (time, sequence, flags) = match metadata {
                Some(metadata) => match metadata.time {
                    DrmEventTime::Monotonic(time) => (
                        Time::<Monotonic>::from(time),
                        u64::from(metadata.sequence),
                        Kind::Vsync | Kind::HwClock | Kind::HwCompletion,
                    ),
                    _ => (
                        Clock::<Monotonic>::new().now(),
                        u64::from(metadata.sequence),
                        Kind::Vsync | Kind::HwCompletion,
                    ),
                },
                None => (Clock::<Monotonic>::new().now(), 0, Kind::Vsync),
            };
            let refresh = self
                .output
                .current_mode()
                .filter(|mode| mode.refresh > 0)
                .map(|mode| {
                    Refresh::fixed(std::time::Duration::from_nanos(
                        1_000_000_000_000 / mode.refresh as u64,
                    ))
                })
                .unwrap_or(Refresh::Unknown);
            feedback.presented(time, refresh, sequence, flags);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{cell::Cell, rc::Rc};
    struct MockSession(Rc<Cell<usize>>);
    impl Session for MockSession {
        type Error = ();
        fn open(&mut self, path: &Path, _: OFlags) -> std::result::Result<OwnedFd, ()> {
            std::fs::File::open(path).map(Into::into).map_err(|_| ())
        }
        fn close(&mut self, fd: OwnedFd) -> std::result::Result<(), ()> {
            self.0.set(self.0.get() + 1);
            drop(fd);
            Ok(())
        }
        fn change_vt(&mut self, _: i32) -> std::result::Result<(), ()> {
            Err(())
        }
        fn is_active(&self) -> bool {
            true
        }
        fn seat(&self) -> String {
            "test-seat".into()
        }
    }
    #[test]
    fn lease_closes_original_once_after_duplicates_drop() -> Result<()> {
        let count = Rc::new(Cell::new(0));
        let lease = SessionDevice::open(MockSession(count.clone()), Path::new("/dev/null"))?;
        let duplicate = lease.duplicate()?;
        drop(duplicate);
        assert_eq!(count.get(), 0);
        drop(lease);
        assert_eq!(count.get(), 1);
        Ok(())
    }
    #[test]
    fn failed_open_does_not_close_an_unowned_descriptor() {
        let count = Rc::new(Cell::new(0));
        let result = SessionDevice::open(
            MockSession(count.clone()),
            Path::new("/dev/null/nonexistent"),
        );
        assert!(result.is_err());
        assert_eq!(count.get(), 0);
    }
}
