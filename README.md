# Kerf

Kerf is a floating Wayland compositor for Linux, written in Rust with Smithay.
It provides workspaces, configurable keybindings, layer-shell panels, clipboard
and drag-and-drop, viewport scaling, and optional rootless Xwayland.

Kerf is experimental. The tested desktop configuration is a single nested output.
The optional DRM/libseat backend requires hardware validation; native session
locking is disabled. See [status](ROADMAP.md) and [security](SECURITY.md).

## Build and run

Install Rust and the Wayland, xkbcommon, EGL/GLES and X11 development libraries.
See [building and running](docs/building-and-running.md) for dependencies and
optional features.

```sh
cargo build --locked
./target/debug/kerf --socket wayland-kerf
# From another terminal in the same session:
WAYLAND_DISPLAY=wayland-kerf foot
```

Run inside an existing X11 or Wayland desktop. Keep its display environment and
`XDG_RUNTIME_DIR`. Super+Enter opens a terminal; Super+Q closes a window;
Super+Shift+E exits.

## Documentation

- [Configuration and controls](docs/configuration.md)
- [Architecture](docs/architecture.md)
- [Testing](docs/testing.md)
- [Native backend testing](docs/native-testing.md)
- [Packaging](docs/packaging.md)
- [Compositor comparison](docs/comparison.md)
- [Contributing](CONTRIBUTING.md)

## License

Kerf is [MIT licensed](LICENSE). Vendored dependencies retain their own licenses;
see [Smithay provenance and local changes](vendor/README.md).
