---
section: Fixed
---
- A stop within a minute after an error of the disk is recorded as a stop when the disk works again. The node asks the
  store for the entry of the stop in any case, and once for the entries that still wait. Before, it could give both up
  without asking, and the next start said that the run had ended without notice. `node.process.stopped` has the new field
  `not_stored_before`: how many entries of the parts, of the scan threads and of the clock the journal misses and no later
  entry tells of. The log says the same in the line `the journal misses the last entries`, which counted only those of the
  parts before (AIO-1110).
