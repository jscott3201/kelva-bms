---
section: Changed
---
- **Breaking (config):** The node runs AHU-0039 of library v0.3.1 on engine 0.13.0. The logic of the rule is
  the same, but its program has a new key, so a node file with the old `program_key` is refused. A fault
  event carries the new key, content id and engine version (AIO-610).
