---
section: Changed
---
- The release build of the node and the `kelva` tool keeps integer overflow checks on, so an
  overflow panics in the field as it does in the tests instead of wrapping into a wrong value. It
  unwinds on a panic and leaves debug assertions off, each for a reason given in `Cargo.toml`. The
  gate's lint part now builds both binaries in that profile with warnings denied, so CI compiles
  the build a release ships. See `docs/testing.md` (AIO-591).
