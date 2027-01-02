---
section: Added
---
- **API:** State the unit of a point whose device does not say it: write `stated_unit` in place of `unit` in the configuration
  file. The node then uses a number for which the device says "no units" or has no such property, and marks it with
  `unit_stated` beside the value and beside the last good one. A device that names another unit, or a read of the unit that
  fails, still makes the point bad. The node writes to no such point until the device names the unit itself (AIO-633).
