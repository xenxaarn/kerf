# Contributing

Start with the [architecture](docs/architecture.md), [build guide](docs/building-and-running.md)
and [test commands](docs/testing.md).

## Changes

- Reproduce a bug with a bounded test before changing its behavior.
- Check the pinned Smithay implementation when using its APIs.
- Keep backend mechanics separate from desktop/protocol policy.
- Use contextual errors and tracing. Avoid unchecked runtime unwraps and unfinished
  implementations. Isolate unsafe code and document its invariants.
- Keep changes focused; run `cargo check` after each small source change.
- Run formatting, relevant regression tests and the four-feature validation gate.
  Update public documentation when behavior or support status changes.

Protocol additions need valid-client coverage, malformed-request tests and checks
that client failure does not terminate the compositor. New output/input features
must account for locking, focus and device lifecycle rather than only the normal path.

Bug reports should include a minimal reproducer, commit/features, configuration,
backend and environment. Remove private application data from logs and captures.
Distinguish verified results from untested behavior; a successful build is not
hardware acceptance.

Kerf is MIT licensed. Preserve dependency notices and do not import incompatible
licensed implementation code. Reference compositor sources may inform behavior,
but protocol specifications and independent tests should drive implementation.
