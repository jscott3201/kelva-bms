---
section: Changed
---
- The note on the node store says what a start will do from v0.5.2 when the database is missing or empty and its log is still
  there: it refuses and alters nothing, so that what the log holds is not lost (AIO-1265).
