# Native backend acceptance

Physical DRM/input, VT and hotplug acceptance is pending. Mock-session and nested
software-renderer tests do not validate these paths. Native locking is disabled.

Use a dedicated Linux test session without sensitive content, save work, and keep
an independent recovery path. Do not replace a working login session or run Kerf
as root/setuid. Native startup acquires devices and changes display modes.

```sh
cargo build --locked --features udev
./target/debug/kerf --probe-hardware --seat seat0 > hardware-probe.json
./target/debug/kerf --native --config /absolute/path/to/test-config.toml
```

Record commit/features, kernel, GPU/driver, libseat provider, display modes, input
devices, configuration, steps and logs for each result. Use PASS, FAIL or BLOCKED;
keep failures until the underlying issue is fixed and retested.

| Gate | Required observation |
|---|---|
| Scanout/input | Correct colors/orientation/damage, usable keyboard/pointer and clean restoration on exit |
| VT lifecycle | No inactive-session input/rendering; repeated resume restores focus/output |
| Hotplug | Controlled active-output replacement and usable recovery without busy retry loops |
| Device loss | Bounded retries, no stale device use or crash |
| Presentation | Frame feedback matches actual page flips and handles missed flips |
| Capture/X11 | Explicitly enabled services work on physical output and revoke/clean up correctly |
| Host compatibility | Nested behavior validated inside a real Wayland desktop |
| Performance | Defined hardware budgets, frame-time/latency measurements and long-run resource behavior |

Multi-output, HiDPI and touch require implementation work before acceptance.

## Native lock gate

Before enabling locking, review every output's scanout/queued-flip lifetime,
VT/device loss and DRM restoration. Confirm protected presentation before lock
acknowledgement, reject stale owner callbacks, and preserve protection on locker
failure. Exercise input, new clients, layers, capture and IPC during recovery.
Authentication integration and independent security review are separate
requirements. Never substitute the non-authenticating test client for a locker.
