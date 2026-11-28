# Architecture

Kerf separates backend mechanics from shared desktop and protocol policy.
Smithay supplies Wayland dispatch, rendering abstractions and device integration;
calloop drives the compositor event loop.

| Module | Responsibility |
|---|---|
| `src/backend/winit.rs` | Nested GLES output, host events and damage submission |
| `src/backend/udev/` | Session leases, DRM/GBM/EGL, libinput, output recovery |
| `src/backend/common.rs` | Client acceptance, dispatch and lifecycle maintenance |
| `src/backend/input.rs` | Shared keyboard/pointer routing and shortcuts |
| `src/protocols/` | Surface commits, shell/layers, selections, capture and lock policy |
| `src/layout/` | Workspaces, focus, placement, move/resize and expanded geometry |
| `src/render/` | Scene overlays, frame pacing and presentation feedback |
| `src/ipc/` | Bounded local status/workspace service |
| `src/xwayland/` | XWM, X11 lifecycle and window integration |
| `src/config.rs`, `src/bindings.rs` | Validated configuration and action bindings |
| `src/state.rs` | Shared runtime state and client data |

## Surface lifecycle

Commit handling first calls Smithay's buffer handler, which validates viewport
state and derives source/destination geometry. Desktop windows, popups and layers
then update their policy state. Rendering consumes that state through Smithay's
surface-tree and damage-tracking helpers. Viewport scaling is not output scaling;
fractional-scale negotiation is not implemented.

## Security boundaries

Session-lock admission excludes desktop rendering/input and rejects capture/IPC.
Unlock requires the confirmed owner object. Native locking is rejected because
output loss and DRM restoration are not yet proven fail-closed.

Application unsafe code is confined to native graphics device construction and
packed-SHM capture writes, with local safety invariants. Upstream dependencies
have separate unsafe code and review requirements. See [security](../SECURITY.md)
and [vendor changes](../vendor/README.md).
