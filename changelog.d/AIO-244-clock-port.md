---
section: Added
---
- The node's crates read time through one clock, which tells monotonic and civil time in one
  reading. On Linux its monotonic time counts while the machine is suspended, so a suspended node
  sees a gap. A simulated clock for tests and the bench is behind a cargo feature, and a build
  without the feature does not contain it (AIO-244).
