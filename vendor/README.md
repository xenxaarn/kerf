# Smithay patches

`smithay/` contains the MIT-licensed crates.io Smithay 0.7.0 source, upstream
commit `a166cf4c94b5aedc332a65aa1dd753e8148829c3`. Published archive SHA-256:
`740cea6927892bc182d5bf70c8f79806c8bc9f68f2fb96e55a30be171b63af98`.
See `smithay/LICENSE.txt`. Registry markers, CI and generated outputs are excluded;
trailing whitespace is normalized. `Cargo.toml.orig` preserves the published
manifest; `Cargo.toml` is the active manifest. The vendor lockfile pins unit tests;
Kerf builds use the root lockfile.

## Local changes

- Replace cgmath 0.18 with glam 0.34.3 (`std`, defaults off), removing
  RUSTSEC-2026-0196/0197 without advisory suppression. Matrix APIs now use `Mat3`;
  this is not an API-compatible replacement for arbitrary Smithay consumers.
- Preserve column-major layout/composition and texture transforms. GL array
  temporaries remain alive through synchronous uniform upload calls.
- Declare Rust 1.85 for glam; the complete graph is tested on Rust 1.100.1, not
  certified on 1.85. Remove unused imports, make the SHM signal-handler cast
  explicit, and replace deprecated atomic age updates with an equivalent SeqCst
  compare-exchange loop.
- Add column-layout/composition and all-eight-transform unit tests.
- Post duplicate-viewport errors on `wp_viewporter`, not `wl_surface`, as required
  by the protocol. `tests/viewport_smoke.py` verifies the error interface/code.

Run `tests/check_vendor.sh`, `tests/check_all.sh` and
`tests/audit_dependencies.sh` for changes. Kerf maintains these patches until an
upstream replacement is adopted. Only Kerf's selected feature configurations are
validated. Dependency auditing does not review local source or upstream unsafe
code; Kerf's source-policy check covers `src/`, not this third-party tree.
