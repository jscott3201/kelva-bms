---
section: Changed
---
- A fault rule goes on with what it remembered when the node was stopped in order and is back before the next run of the
  rule is due. Its first run after that says `not_evaluated` with the reason `restarted`, and the next one can say `fault`
  or `clear` again. After a longer stop, a crash or a gap that nobody can measure it starts fresh, as before. So it
  does when one of its points was given another object or another device, but not for a new address or name (AIO-685).
