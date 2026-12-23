---
section: Changed
---
- **Breaking (API):** A fault rule that panics ends neither its thread nor another rule: it starts fresh, and is parked
  after a second panic within an hour. `not_evaluated` has a new reason for it, with the code `parked`, and `because`
  says why. A rule for whose time the engine has no place, because the clock is wrong, is parked too; before, it said
  `engine_refused` in each frame. A run can begin because of `panicked`. The reason `loading` no longer has an
  `engine_message`: a rule whose engine cannot be built is parked at once and has the text there. `inputs` of an event
  can be shorter than the inputs of the rule, or empty, when the rule panicked or is parked (AIO-663).
