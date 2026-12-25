---
section: Migration notes
---
- The body of the entry `faults.rule.answered` in the node journal has two new fields, `stored_state` and
  `stored_state_gap_ns`. This build cannot read a fault event that an earlier build stored. The node starts all the same,
  and new events are stored. But the list of events is refused with 500 and `unreadable_event` at the first old event, and a
  request with `?after=` and the number in that answer gets past one old event at a time. The id of an old event is refused
  with 409 and `unknown_event`. A stream says `all_stored` in `event_log` all the same, and its `last_events` is null until
  the rule has a new event. To have a list without old events, stop the earlier build first, and look for `claims_left=0` in
  the last lines of its log. With another number, a value may still be on the equipment: start that build again when the
  device answers, and stop it again. Without a number nobody knows, so look at every point in the `allow_list`. Then move
  the store file away, with its `-wal` and `-shm` files, before the first start of this build. The claims with their
  history, the fault events and the node journal go with it. A client of the API that refuses unknown fields has to take
  `stored_state` in `run`, an object or null (AIO-687).
