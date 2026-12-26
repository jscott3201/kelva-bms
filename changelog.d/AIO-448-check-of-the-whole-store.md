---
section: Changed
---
- The design notes say that the daily check of the node store comes with v0.3 instead of v0.2, checks the whole file at
  once, stores what it finds at once, and never ends a condition with a run that was cut off (AIO-448).
