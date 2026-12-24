---
section: Added
---
- A fault rule that finds that time went back, which should never happen, starts fresh with `clock_step` once its inputs
  were read again, and the log has an error with its name. The first time after a start of the node every other rule does
  the same. A rule that finds it twice within an hour is parked as `clock_out_of_range` (AIO-692).
