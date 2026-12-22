---
section: Added
---
- The node store has a journal: one append-only record for the whole node, in which each entry has a number, who
  acted, and a SHA-256 over all of it and over the hash of the entry before. Its first entries are the start and the
  stop of the node. A start has the versions of the node and of its engine, and says whether the run before it
  stopped, ended without notice, or that this is not known. A stop has its cause, the parts that did not stop in time, and how many values
  may still be on the equipment. A start whose entry cannot be stored does not run, and a stop waits up to 10 seconds
  for its own. The first start adds the tables `base_journal`, `base_journal_subject` and `base_service` to a store.
  No API or page shows the journal yet (AIO-611).
