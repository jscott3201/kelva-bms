---
section: Changed
---
- **Breaking (config):** The check of the node file refuses what no row of a site configuration can hold: a number of a
  `range` below -9007199254740991 or above 9007199254740991, and a name, a reason or a `confirmed_by` in which nobody can
  see anything (AIO-1029).
