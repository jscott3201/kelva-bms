---
section: Changed
---
- **Breaking (API):** A sample says which start of the node took it in: `last_sample.start` takes the place
  of `last_sample.boot`. The number is kept in the node store. It begins at 1 and is higher at each start,
  also after a kill or after the clock was set back; before, it was the time of day of the start. A node that
  cannot store its number does not start. A table of the store that is not as this version makes it is
  refused by its name, before anything is written, whichever part it belongs to. When a table is changed
  while the node runs, the answers say so: `table` stands beside `cause` in `event_log` and in a rule's
  `last_error`, with the cause `wrong_file` where it was `failed`, and the refusal of a request names the
  table too (AIO-457).
