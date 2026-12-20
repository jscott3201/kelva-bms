---
section: Added
---
- The crates of the node share one store: one SQLite file that is opened once and belongs to the node by a
  number in its header. A database of another program is refused before anything is changed in it. A change
  counts as stored only when it is on the disk and the database, its log and the index of the log are still
  at their paths. When nobody can know whether it is stored, the store says so. Of a change that is given up
  nothing is stored, also when the disk is full in the middle of it. A fault event of which nobody knows
  waits and is never stored twice. An orderly stop leaves the files alone that somebody has put in the place
  of the store's, and a start is refused while another process still has a log open that was deleted
  (AIO-71).
