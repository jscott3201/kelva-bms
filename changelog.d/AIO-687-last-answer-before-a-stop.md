---
section: Added
---
- After a planned stop and the next start of the node, `last_evaluated_at` of a fault rule has the time at which the rule last
  said `fault` or `clear`. Until now it had only what the last event says. It still has that after a loss of power or a kill,
  and when a stop leaves no entry. The event recorder stores the time as the last thing that it does, in an entry
  `faults.rule.stopped` of the node journal, which is no fault event. In most cases the log says why there is none
  (AIO-687).
