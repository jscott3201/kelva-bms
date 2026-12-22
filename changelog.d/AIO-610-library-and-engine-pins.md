---
section: Changed
---
- **Breaking (config):** The node takes the fault rules of library v0.3.1 and runs them on engine 0.13.0. The
  logic of AHU-0039 is the same, but its program has a new key, so a node file with the old `program_key` is
  refused. A fault event names the new key, content id and engine version (AIO-610).
