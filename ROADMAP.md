# Status and roadmap

Kerf is experimental and has no initial release.

## Implemented

- Single-output nested desktop: floating windows, nine workspaces, configuration,
  layers, popups, move/resize/maximize/fullscreen, selections and drag-and-drop.
- Viewporter crop/scale, optional SHM capture and bounded same-UID IPC.
- Optional rootless Xwayland; cross-protocol selection/DnD bridging is disabled.
- Experimental nested session-lock isolation; native locking is rejected.
- Single-output native backend implementation, pending physical acceptance.

## Release gates

- Validate real GPU/input, VT switching, hotplug, device recovery and restoration.
- Implement/review native fail-closed locking and authentication integration.
- Complete intended multi-output, HiDPI/fractional-scale and touch support.
- Broaden client/host compatibility, native presentation and capture testing.
- Complete longer stability runs, hardware performance budgets and security review.
- Validate production packaging, dependency notices and supported target systems.

The [source comparison](docs/comparison.md) records concrete gaps relative to
Mutter and KWin. [Testing](docs/testing.md) describes automated coverage;
[native acceptance](docs/native-testing.md) lists the separate hardware gates.
