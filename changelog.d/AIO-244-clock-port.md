---
section: Added
---
- The node's crates read time through one clock, which tells monotonic and civil time in one
  reading. On Linux its monotonic time counts through a suspend of the operating system, so the node
  sees that gap. It does not see a pause of a virtual machine by its hypervisor. A simulated clock
  for tests and the bench is behind a cargo feature, and a build without the feature does not
  contain it (AIO-244).
