---
section: Added
---
- `kelva-points` has point records, samples and the latest-value table in memory. Every value comes in
  through one intake, which checks its kind, that it is finite and that it is in the declared range,
  and stamps it with the receive time, the boot counter and a sequence number. A reader gets the
  value only together with its quality: ok, stale, bad with its cause, down, disabled or never read.
  A value that fails a check is dropped, and a value whose age is unknown is stale (AIO-67).
