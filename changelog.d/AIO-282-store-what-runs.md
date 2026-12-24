---
section: Added
---
- The node stores the program of its fault rule, the revision of it and the binding to the points before the rule runs,
  with the journal entries `runtime.program.stored` and `runtime.binding.stored`. A start with the same rule and the same
  points adds nothing. A store that does not take them refuses the start, and so does one that another program keeps
  busy for more than 5 seconds. A binding that cannot be read is replaced by a new one, and a rule whose stored program
  cannot be read is parked with the new reason `program_unreadable` (AIO-282).
