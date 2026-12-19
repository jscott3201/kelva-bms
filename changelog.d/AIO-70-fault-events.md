---
section: Added
---
- Store what a fault rule says as events in an SQLite file: one for each change of the answer, its
  reason, its out of service mark or the run of the program, with the inputs, the outputs and the times
  it was worked out from. A reader follows them by number. "Not evaluated" stays apart from "clear" after
  a restart and while the disk is full. When frames are dropped the next one is an event that says how
  many, because a fault can have come and gone in them (AIO-70).
