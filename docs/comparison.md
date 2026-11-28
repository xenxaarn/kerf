# Compositor comparison

Source inspection, 2026-11-28. These are pinned development snapshots, not a
performance benchmark or a claim of feature parity:

- [Mutter](https://gitlab.gnome.org/GNOME/mutter/-/tree/30405578e2c9bab5b3d1af4ab31bd8d3cea81615): `30405578e2c9bab5b3d1af4ab31bd8d3cea81615`
- [KWin](https://invent.kde.org/plasma/kwin/-/tree/c279341bd5a957c1cdb7c201231751255b7c2d6d): `c279341bd5a957c1cdb7c201231751255b7c2d6d`

Both repositories were cloned and the files below inspected. Neither compositor
was built or run for this comparison. Source presence alone does not establish
runtime correctness. GPL implementation code was not copied into Kerf.

## Documentation

Mutter's README links to separate build, code-overview, debugging and monitor
configuration guides. KWin's README defines project scope, with contributor and
testing instructions in separate files. Kerf follows that separation: a short
README, task-oriented guides, an architecture map and explicit support limits.

Sources: Mutter `README.md`, `doc/building-and-running.md`, `doc/code-overview.md`,
`doc/monitor-configuration.md`; KWin `README.md`, `CONTRIBUTING.md`, `doc/TESTING.md`.
These are organizational references, not documentation copied under another license.

## Implementation gaps

Paths below are relative to the pinned repositories above.

| Area | Mutter source | KWin source | Kerf status |
|---|---|---|---|
| Monitor configuration | `src/backends/meta-monitor-manager.c` | `src/outputconfigurationstore.cpp` | Single output; no equivalent multi-output configuration policy |
| Viewport crop/scale | `src/wayland/meta-wayland-viewporter.c` | `src/wayland/viewporter_interface.cpp` | Implemented through Smithay; pixel and invalid-request tests |
| Fractional scale | `src/wayland/meta-wayland-fractional-scale.c` | `src/wayland/fractionalscale_v1.cpp` | No protocol registration or output-scale policy |
| Named cursor requests | `src/wayland/meta-wayland-cursor-shape.c` | `src/wayland/cursorshape_v1.cpp` | No cursor-shape registration; client cursor surfaces supported |
| Touch | `src/wayland/meta-wayland-touch.c` | `src/touch_input.cpp` | No touch event-routing implementation or advertised touch capability |
| Capture integration | `src/backends/meta-screen-cast.c` | `src/plugins/screencast/screencastmanager.cpp` | Opt-in SHM screencopy; no PipeWire/portal integration |
| Testing | `src/tests/viewport-tests.c`, `doc/building-and-running.md` | `autotests/`, `doc/TESTING.md` | Rust tests, isolated Xvfb wire/pixel tests; physical acceptance pending |

Locking is not a direct protocol checkbox comparison: Mutter serves desktop
shells including GNOME Shell; KWin initializes KScreenLocker integration in
`src/wayland_server.cpp`. Kerf's nested lock protocol is not equivalent to a
complete authenticated desktop lock service. Native locking remains disabled.

## Implemented from this comparison

A wire client first reproduced the missing `wp_viewporter` global in Kerf. The
implementation registers Smithay's handler and uses its existing commit/render
integration. Tests verify source cropping, destination scaling, viewport removal,
and exact errors for zero destination, duplicate viewport and out-of-buffer source.

The duplicate-object test exposed Smithay posting `viewport_exists` on
`wl_surface` instead of `wp_viewporter`. The protocol XML and both reference
implementations identify the manager as the error object. The local Smithay patch
corrects that target; the same wire test now passes. No reference implementation
code was imported.

The remaining gaps require coordinated policy, rendering and input changes—not
just advertising globals. They remain tracked in [the roadmap](../ROADMAP.md).
