---
section: Migration notes
---
- The body of the entry `faults.rule.answered` in the node journal has two new fields, `stored_state` and
  `stored_state_gap_ns`. This build cannot read a fault event that an earlier build stored: the list of events ends before
  it, with `ends_before_unreadable`, and a stream says `unavailable` in `event_log` while such an event is the newest of a
  rule. The node starts all the same, and new events are stored. To have a list without damage, stop the earlier build
  first, and look for `claims_left=0` in the last lines of its log. With another number, a value may still be on the
  equipment: start that build again when the device answers, and stop it again. Without a number nobody knows, so look at
  every point in the `allow_list`. Then move the store file away, with its `-wal` and `-shm` files, before the first start
  of this build. The claims with their history, the fault events and the node journal go with it. A client of the API that
  refuses unknown fields has to take `stored_state` in `run`, an object or null (AIO-687).
