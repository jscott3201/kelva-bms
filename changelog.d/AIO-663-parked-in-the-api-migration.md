---
section: Migration notes
---
- Whoever reads the reason of a `not_evaluated` from the API, in an event or in what a rule says now: `loading` has no
  `engine_message` any more, which was a required field, so do not read it. A client that refuses codes it does not
  know has to take the new code `parked`, with the fields `because` and `engine_message`, a text or null, and `panicked`
  in `began_because` of a run. A rule that is `parked` finds no fault until the node starts again, so do not show it as
  one that is about to begin (AIO-663).
