---
section: Changed
---
- The note on the node store says what a start will do from v0.5.2 when the database is missing or empty and its log is still
  there: it refuses and alters nothing, so that what the log holds is not lost. It also
  refuses to begin a new store in the folder of a lost one, whether a log is there or not. A first start that was cut short goes on (AIO-1265).
