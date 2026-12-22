---
section: Migration notes
---
- Whoever reads the last sample of a point from the API, in an answer or on the event stream, reads
  `last_sample.start` in place of `last_sample.boot`. It orders samples together with `sequence`, as before.
  The numbers are small now: they begin at 1 for each node store, so do not compare them with a `boot` that
  was kept from an earlier build, which was a time in milliseconds. A client that refuses unknown fields has
  to take `table`, a text or null, in an `event_log` that is `unavailable` and in `last_error`. A node store
  needs no change: the first start adds the table `base_start` (AIO-457).
