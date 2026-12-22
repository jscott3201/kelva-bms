---
section: Changed
---
- **Breaking (API):** A sample says which start of the node took it in: `last_sample.start` takes the place
  of `last_sample.boot`. The number is kept in the node store. It begins at 1 and is higher at each start,
  also after a kill or after the clock was set back; before, it was the time of day of the start. A store that
  was restored from a copy goes on from the copy's number. A node that cannot store its number does not start.
  A table of the store that is not as this version makes it is refused by its name at the start, before
  anything is written, whichever part it belongs to. While the node runs the tables are not compared, but when
  a statement fails or a row cannot be read because somebody changed one, the answers name it: `table` stands
  beside `cause` in `event_log` and in a rule's `last_error`, with the cause `wrong_file` where it was `failed`,
  and the text of a refused question or command has the name too. A command whose key belongs to a claim in
  such a table is refused with `storage_failed` and `same_key`, where it was `earlier_claim_unreadable` and
  `new_key`: the same key gives the claim again once the table is put right (AIO-457).
