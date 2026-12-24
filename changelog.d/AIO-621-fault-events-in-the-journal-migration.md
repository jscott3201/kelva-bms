---
section: Migration notes
---
- The fault events have moved from the table `faults_event` into the node journal. A node store written by an earlier
  build is refused at start as one of another shape: the node does not start, nothing is sent, and the file stays as it
  is. Stop the earlier build first, and look for `claims_left=0` in the last lines of its log. With another number, a
  value may still be on the equipment: start that build again when the device answers, and stop it again. Without a
  number nobody knows, so look at every point in the `allow_list`. Then move the store file away, with its `-wal` and
  `-shm` files, before the first start of this build. The claims with their history, the fault events and the node
  journal go with it. A client of the API has to take numbers of events that do not follow one another (AIO-621).
