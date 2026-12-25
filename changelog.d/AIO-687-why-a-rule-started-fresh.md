---
section: Added
---
- **API:** After a start of the node, the events of a fault rule say what became of the state that the last stop had stored:
  `run.stored_state` has the code `restored`, or why the rule started fresh, such as `gap_too_long`, `other_instance` after a
  change in the configuration file, or `damaged`. `gap_ms` in it says how long it was from the last run before the stop to the
  next moment at which the rule could go on, where that counted. The entry in the journal has the same in `stored_state` and
  `stored_state_gap_ns` (AIO-687).
