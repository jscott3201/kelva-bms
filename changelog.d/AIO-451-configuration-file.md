---
section: Added
---
- **CLI:** `kelva-node --check` finds more mistakes in a configuration file: a priority that the node never writes
  at, levels in the wrong order, and a text point on the list of those that may be commanded. The file takes
  `commands_per_minute` in `[api]`, from 1 to 600, which is 30 without it (AIO-451).
