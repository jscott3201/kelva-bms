---
section: Added
---
- A fault rule starts fresh when it had no new reading of an input for longer than the input may be silent. Events and
  the API give the new cause `input_gap` for it. After a lost subscription or a step of the clock a rule also waits for
  a new reading of each input concerned; the parts of the node that find such a loss are not connected yet (AIO-692).
