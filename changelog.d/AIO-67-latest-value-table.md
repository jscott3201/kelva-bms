---
section: Added
---
- `kelva-points` has point records, samples and the latest-value table in memory. Every value comes in
  through one intake, which checks its kind, that it is finite and that it is in the declared range.
  It is stamped with the time at which it arrived, the boot counter and a sequence number, and ages
  from its arrival however long it waited. What is older than the newest that is known of the point
  is refused. A reader gets a value to act on only when its quality is ok. A point that is stale, bad
  or down shows its last good value beside the quality, with the age of that value. The unit of a
  number says whether it is absolute or a difference (AIO-67).
