---
section: Migration notes
---
- The table of the fault events, `faults_event`, has a new column, `run_offset_ms`. A node store written by an
  earlier build is refused at start as one of another shape: the node does not start, and nothing is sent. Stop
  the earlier build first, and look for `claims_left=0` in the last lines of its log. With another number, a
  value may still be on the equipment: start that build again when the device answers, and stop it again.
  Without a number nobody knows, so look at every point in the `allow_list`. Then move the store file away, with
  its `-wal` and `-shm` files, before the first start of this build. Everything the file holds goes with it: the
  claims with their history, the fault events and the node journal. This build does not read the moved file, so
  keep it only to look back. A value that is still in a slot then is listed as an orphan for a person
  (AIO-462).
