---
section: Added
---
- A fault rule starts fresh when it had no new reading of an input for longer than the input may be silent. Events and
  the API give the new cause `input_gap` for it. After a lost subscription or a step of the clock a rule also waits for
  a new reading of each input concerned. The node tells the rules of each step forward of its clock;
  nothing finds a lost subscription yet (AIO-692).
