# Building and running

Kerf requires Linux, Rust stable, a C toolchain and pkg-config. The validated
build environment uses Rust 1.100.1 on Debian 13; an older minimum toolchain has
not been established for the complete dependency graph.

## Dependencies

Debian packages for the nested backend:

```sh
sudo apt install build-essential pkg-config libwayland-dev libxkbcommon-dev \
  libegl1-mesa-dev libgles2-mesa-dev libx11-dev libxcursor-dev libxi-dev \
  libxrandr-dev libxinerama-dev
cargo build --locked
```

The lockfile pins Rust dependencies, including a local [Smithay patch](../vendor/README.md).
A terminal such as `foot` is needed for the default launch binding.

## Nested backend

```sh
./target/debug/kerf --socket wayland-kerf
WAYLAND_DISPLAY=wayland-kerf foot
```

Run the client from a second terminal with the same `XDG_RUNTIME_DIR`. Do not
replace the host display variables when starting Kerf. Omitting `--socket` selects
a free name from `wayland-1` through `wayland-63`.

## Optional features

| Cargo feature | Purpose | Additional dependencies |
|---|---|---|
| `udev` | DRM/GBM, libinput, libseat backend and hardware probe | `libudev-dev libseat-dev libdrm-dev libgbm-dev libinput-dev` |
| `xwayland` | Rootless X11 applications | `xwayland` at runtime; `xterm` for tests |

```sh
cargo build --locked --features xwayland
# Set xwayland = true in the startup configuration, then run Kerf.
cargo build --locked --features udev
./target/debug/kerf --probe-hardware --seat seat0
```

The probe is read-only; success does not establish working scanout. Native startup
uses `--native` and acquires devices through libseat. Follow the
[native testing procedure](native-testing.md) before using it.
`--seat` applies only to the probe; libseat selects the runtime seat.

## Diagnostics

`RUST_LOG` overrides `--log`. For a reproducible report, include the commit,
features, configuration, backend, GPU/driver and steps that trigger the problem.

```sh
RUST_LOG=kerf=debug ./target/debug/kerf --config config/example.toml
```

Logs and screenshots can contain application data; review them before sharing.
