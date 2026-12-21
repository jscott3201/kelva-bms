---
section: Added
---
- The gate holds the crates to the layer order in `AGENTS.md`. Its lint part refuses a dependency
  on a crate in a layer above or between two services, any crate of the node but `kelva-base` in
  the `kelva` tool's build, and `kelva-base`'s simulated clock turned on outside
  `[dev-dependencies]`, so neither binary can ship a steppable clock. It also checks each crate on
  its own, so a crate that compiles only because another turns a feature on fails. See
  `docs/testing.md` (AIO-593).
