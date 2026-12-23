---
section: Changed
---
- **Breaking (API):** A fault rule that panics ends neither its thread nor another rule: it starts fresh, and is parked
  after a second panic within an hour. `not_evaluated` has a new reason for it, with the code `parked`, and `because`
  says why. A run can begin because of `panicked`. The reason `loading` no longer has an `engine_message`: a rule whose
  engine cannot be built is parked at once and has the text there (AIO-663).
