---
section: Added
---
- **API:** A fault rule that panics ends neither its thread nor another rule: it starts fresh, and is parked after a
  second panic within an hour. The reason `parked` of `not_evaluated` says why, `loading` no longer has an
  `engine_message`, and a run can begin because of `panicked` (AIO-663).
