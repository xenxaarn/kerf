//! The only native EGL/GLES initialization boundary containing unsafe calls.
use anyhow::{Context, Result};
use smithay::backend::{
    allocator::gbm::GbmDevice,
    drm::DrmDeviceFd,
    egl::{EGLContext, EGLDisplay},
    renderer::gles::GlesRenderer,
};
pub(super) fn create_renderer(gbm: &GbmDevice<DrmDeviceFd>) -> Result<GlesRenderer> {
    // SAFETY: Smithay exclusively manages this EGL display. The owned GBM clone
    // and its DRM fd are retained by EGLDisplay; no other code calls eglTerminate.
    let display = unsafe { EGLDisplay::new(gbm.clone()) }.context("create GBM EGL display")?;
    let context = EGLContext::new(&display).context("create GLES context")?;
    // SAFETY: This freshly-created context has never been made current on any
    // other thread. Its renderer stays on the compositor event-loop thread.
    unsafe { GlesRenderer::new(context) }.context("create GLES renderer")
}
