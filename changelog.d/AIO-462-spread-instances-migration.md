---
section: Migration notes
---
- The table of the fault events, `faults_event`, has a new column, `run_offset_ms`. A node store from an
  earlier build is refused at start as one of another shape: the node does not start, and nothing is sent.
  Stop the earlier build so that it releases its claims, then move its store file away, with its `-wal` and
  `-shm` files, before the first start of this build. The history of claims and the fault events go with it
  (AIO-462).
