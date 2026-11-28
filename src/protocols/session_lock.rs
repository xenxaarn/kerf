//! Fail-closed lock ownership and guarded protocol dispatch. Disabled by default.
#[derive(Debug)]
pub struct LockGate<T> {
    owner: Option<T>,
    confirmed: bool,
}
impl<T> Default for LockGate<T> {
    fn default() -> Self {
        Self {
            owner: None,
            confirmed: false,
        }
    }
}
impl<T: PartialEq> LockGate<T> {
    pub fn owns(&self, owner: &T) -> bool {
        self.owner.as_ref() == Some(owner)
    }
    pub fn can_unlock(&self, owner: &T) -> bool {
        self.confirmed && self.owns(owner)
    }
    pub fn request(&mut self, owner: T) -> bool {
        if self.owner.is_some() {
            return false;
        }
        self.owner = Some(owner);
        self.confirmed = false;
        true
    }
    pub fn confirm_protected_frame(&mut self, owner: &T) -> bool {
        if self.owner.as_ref() != Some(owner) {
            return false;
        }
        self.confirmed = true;
        true
    }
    pub fn unlock(&mut self, owner: &T) -> bool {
        if !self.confirmed || self.owner.as_ref() != Some(owner) {
            return false;
        }
        self.owner = None;
        self.confirmed = false;
        true
    }
    pub fn is_locked(&self) -> bool {
        self.owner.is_some()
    }
    // Deliberately no disconnect-to-unlock transition. A dead owner remains locked.
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn foreign_or_unconfirmed_unlock_is_rejected() {
        let mut gate = LockGate::default();
        assert!(gate.request(1));
        assert!(!gate.unlock(&1));
        assert!(!gate.confirm_protected_frame(&2));
        assert!(gate.confirm_protected_frame(&1));
        assert!(!gate.unlock(&2));
        assert!(gate.is_locked());
        assert!(gate.unlock(&1));
        assert!(!gate.is_locked());
    }
    #[test]
    fn stale_frame_or_owner_cannot_confirm_successor() {
        let mut gate = LockGate::default();
        assert!(gate.request(1));
        assert!(gate.confirm_protected_frame(&1));
        assert!(gate.unlock(&1));
        assert!(gate.request(2));
        assert!(!gate.confirm_protected_frame(&1));
        assert!(!gate.can_unlock(&1));
        assert!(!gate.can_unlock(&2));
        assert!(gate.confirm_protected_frame(&2));
        assert!(gate.can_unlock(&2));
    }
    #[test]
    fn competing_locker_cannot_replace_owner() {
        let mut gate = LockGate::default();
        assert!(gate.request(1));
        assert!(!gate.request(2));
        assert!(gate.is_locked());
        assert!(!gate.unlock(&2));
    }
}

use crate::state::CompositorState;
use smithay::{
    output::Output,
    reexports::{
        wayland_protocols::ext::session_lock::v1::server::{
            ext_session_lock_manager_v1::ExtSessionLockManagerV1,
            ext_session_lock_surface_v1::ExtSessionLockSurfaceV1, ext_session_lock_v1 as lock,
        },
        wayland_server::{
            backend::ObjectId,
            protocol::{wl_output::WlOutput, wl_surface::WlSurface},
            Client, DataInit, Dispatch, DisplayHandle, Resource,
        },
    },
    wayland::session_lock::{
        ExtLockSurfaceUserData, LockSurface, SessionLockHandler, SessionLockManagerGlobalData,
        SessionLockManagerState, SessionLockState, SessionLocker,
    },
};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

pub struct LockRuntime {
    manager: SessionLockManagerState,
    pub gate: LockGate<ObjectId>,
    visible: Arc<AtomicBool>,
    owner: Option<lock::ExtSessionLockV1>,
    pending: Option<SessionLocker>,
    pub surfaces: Vec<(Output, LockSurface)>,
}
impl LockRuntime {
    pub fn new(handle: &DisplayHandle) -> Self {
        let visible = Arc::new(AtomicBool::new(false));
        let filter = visible.clone();
        let manager = SessionLockManagerState::new::<CompositorState, _>(handle, move |client| {
            filter.load(Ordering::Relaxed)
                && client.get_data::<crate::state::ClientState>().is_some()
        });
        Self {
            manager,
            gate: LockGate::default(),
            visible,
            owner: None,
            pending: None,
            surfaces: Vec::new(),
        }
    }
    pub fn enable(&self, enabled: bool) {
        self.visible.store(enabled, Ordering::Relaxed);
    }
    pub fn is_locked(&self) -> bool {
        self.gate.is_locked()
    }
    pub fn surface(&self, output: &Output) -> Option<WlSurface> {
        self.surfaces
            .iter()
            .find(|(candidate, surface)| candidate == output && surface.alive())
            .map(|(_, surface)| surface.wl_surface().clone())
    }
    pub fn owner_id(&self) -> Option<ObjectId> {
        self.owner.as_ref().map(Resource::id)
    }
    pub fn presented(&mut self) {
        if let Some(confirmation) = self.pending.take() {
            if self
                .gate
                .confirm_protected_frame(&confirmation.ext_session_lock().id())
            {
                confirmation.lock();
            }
        }
    }
    pub fn configure(&self, output: &Output) {
        if let Some(mode) = output.current_mode() {
            for (candidate, surface) in &self.surfaces {
                if candidate == output && surface.alive() {
                    let size = (mode.size.w as u32, mode.size.h as u32).into();
                    if surface.current_state().size != Some(size) {
                        surface.with_pending_state(|state| state.size = Some(size));
                        surface.send_configure();
                    }
                }
            }
        }
    }
}
impl CompositorState {
    pub fn lock_focus(&self) -> Option<crate::protocols::keyboard_focus::KeyboardFocus> {
        self.space
            .outputs()
            .next()
            .and_then(|output| self.session_lock.surface(output))
            .map(Into::into)
    }
    pub fn enforce_lock_focus(&mut self) {
        if !self.session_lock.is_locked() {
            return;
        }
        self.moving = None;
        self.resizing = None;
        self.last_input = None;
        self.drag_icon = None;
        self.dnd_pending_motion = false;
        let serial = smithay::utils::SERIAL_COUNTER.next_serial();
        if let Some(keyboard) = self.seat.get_keyboard() {
            keyboard.unset_grab(self);
            keyboard.set_focus(self, self.lock_focus(), serial);
        }
        if let Some(pointer) = self.seat.get_pointer() {
            pointer.unset_grab(self, serial, 0);
            let focus = self.surface_under_pointer();
            pointer.motion(
                self,
                focus,
                &smithay::input::pointer::MotionEvent {
                    location: self.pointer_location,
                    serial,
                    time: 0,
                },
            );
            pointer.frame(self);
        }
    }
}
impl SessionLockHandler for CompositorState {
    fn lock_state(&mut self) -> &mut SessionLockManagerState {
        &mut self.session_lock.manager
    }
    fn lock(&mut self, confirmation: SessionLocker) {
        if !self.session_lock.visible.load(Ordering::Relaxed)
            || !self
                .session_lock
                .gate
                .request(confirmation.ext_session_lock().id())
        {
            return;
        }
        self.session_lock.owner = Some(confirmation.ext_session_lock().clone());
        self.session_lock.pending = Some(confirmation);
        self.dismiss_popups();
        self.popup_grab = None;
        self.suppressed_keys.clear();
        self.enforce_lock_focus();
        tracing::info!("Lock requested; awaiting protected presentation");
    }
    fn unlock(&mut self) {
        let Some(owner) = self.session_lock.owner.as_ref() else {
            return;
        };
        if !self.session_lock.gate.unlock(&owner.id()) {
            return;
        }
        self.session_lock.owner = None;
        self.session_lock.pending = None;
        self.session_lock.surfaces.clear();
        self.restore_focus();
        tracing::info!("Session unlocked by confirmed owner");
    }
    fn new_surface(&mut self, surface: LockSurface, output: WlOutput) {
        if let Some(output) = self
            .space
            .outputs()
            .find(|candidate| candidate.owns(&output))
            .cloned()
        {
            if let Some(mode) = output.current_mode() {
                surface.with_pending_state(|state| {
                    state.size = Some((mode.size.w as u32, mode.size.h as u32).into())
                });
            }
            self.session_lock.surfaces.push((output, surface));
        }
    }
}
// Guard exact object ownership BEFORE calling Smithay 0.7's implementation:
// its InvalidUnlock error path still invokes the handler's unlock callback.
impl Dispatch<lock::ExtSessionLockV1, SessionLockState> for CompositorState {
    fn request(
        state: &mut Self,
        client: &Client,
        resource: &lock::ExtSessionLockV1,
        request: lock::Request,
        data: &SessionLockState,
        handle: &DisplayHandle,
        init: &mut DataInit<'_, Self>,
    ) {
        let owner = state.session_lock.gate.owns(&resource.id());
        match &request {
            lock::Request::UnlockAndDestroy
                if !state.session_lock.gate.can_unlock(&resource.id()) =>
            {
                resource.post_error(
                    lock::Error::InvalidUnlock,
                    "only the confirmed lock owner may unlock",
                );
                return;
            }
            lock::Request::GetLockSurface { output, .. }
                if !owner
                    || !state
                        .space
                        .outputs()
                        .any(|candidate| candidate.owns(output)) =>
            {
                resource.post_error(
                    lock::Error::Role,
                    "lock surface requires current owner and output",
                );
                return;
            }
            _ => {}
        }
        <SessionLockManagerState as Dispatch<lock::ExtSessionLockV1,SessionLockState,Self>>::request(state,client,resource,request,data,handle,init);
    }
}
smithay::reexports::wayland_server::delegate_global_dispatch!(CompositorState:[ExtSessionLockManagerV1:SessionLockManagerGlobalData]=>SessionLockManagerState);
smithay::reexports::wayland_server::delegate_dispatch!(CompositorState:[ExtSessionLockManagerV1:()]=>SessionLockManagerState);
smithay::reexports::wayland_server::delegate_dispatch!(CompositorState:[ExtSessionLockSurfaceV1:ExtLockSurfaceUserData]=>SessionLockManagerState);
