---
section: Migration notes
---
- Before you upgrade from v0.2: this version needs a new node store. It does not start on a store that v0.2 wrote, sends
  nothing then, and converts nothing. The fault events, the journal, the site revisions and the record of commands stay in
  the old store. Only v0.2 knows what it has left on the equipment, so the order matters (AIO-1035):
  1. Leave the program of v0.2, its node file and its store with the `-wal` and `-shm` files where they are. If the store
     is moved away, v0.2 begins with an empty one after a crash and releases nothing.
  2. Copy the node file under another name, with the same ids, `allow_list` and `level_table`. Give the copy a new `path`
     in `[store]`, and name the time zone of the site as `time_zone` in `[site]` if it is not there.
  3. Check the copy with `kelva-node --check` of this version while v0.2 runs. Go on when it is accepted and the first
     start would publish what you expect.
  4. Stop v0.2 and look for `claims_left=0` in its line `the node has stopped`. With any other answer, or none, start v0.2
     again with its own file, and stop it again when the device answers. If v0.2 is down already, after a crash or a loss
     of power, start it once more with its own file and store, and stop it then. Do not start this version first: with a
     new store it says `claims_left=0` also when a value of v0.2 is still on the equipment.
  5. Look through the log of this last run of v0.2 for the line `a slot of the node holds a value without a claim`.
     `claims_left` does not count these values. Release each one on the device yourself.
  6. Start this version with the copy, and change the service to it. When every device has answered, look for the same
     line in its log.
  7. To go back to v0.2, take the same steps the other way round: stop this version, look for `claims_left=0`, and start
     v0.2 with its own node file and its old store.
