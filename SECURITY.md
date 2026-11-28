# Security

Kerf is experimental. Do not use it as a trusted physical screen locker.
Native locking is disabled; nested locking protects only the nested scene, not
the host desktop. Locker authentication is outside the test fixture's scope.

## Boundaries

- Capture is opt-in and grants connected clients screen-read access without
  per-application consent. Reload can revoke pending/new capture requests.
  Packed-SHM copies are range checked, capped at 64 MiB and isolated in a dedicated
  unsafe module. Smithay provides mapping/SIGBUS handling.
- IPC is opt-in: an owned private runtime directory, 0600 socket, same-UID
  credentials, 16-peer limit, 4-KiB requests and two-second deadlines.
  It exposes status/workspace commands, not arbitrary command execution.
  This does not isolate compromised applications running as the same user.
- Nested lock admission blocks desktop input/rendering, capture and IPC. Unlock
  requires the confirmed owner object; owner death leaves a black scene.
- X11 clients within the optional Xwayland server are not isolated from each other.
  Wayland/X11 selection and drag-and-drop bridging is disabled.
- Configuration accepts bounded regular files. Nonblocking open rejects FIFOs,
  but synchronous regular-file I/O can still stall on unhealthy storage.

## Verification

Run `tests/check_all.sh`, `tests/check_vendor.sh` and
`tests/audit_dependencies.sh`. The dependency audit denies warnings; no advisory
is suppressed. Raw before/after cgmath-removal reports are retained in `security/`.
The local [Smithay patches](vendor/README.md) require ongoing review independently
of the advisory database.

The [focused review](security/REVIEW-2026-11-28.md) and wire tests cover selected
paths, not complete protocol conformance or memory safety. Broader fuzzing,
multi-user denial tests, independent review and native locking/recovery validation
remain open. See [native testing](docs/native-testing.md).

Security reports should include affected commits, a minimal reproducer and impact.
Do not include credentials or private screen contents. No private reporting
endpoint is configured in this repository.
