---
section: Changed
---
- The recorder of the fault events can no longer keep the node store from the commands: a change of it that has the store
  for longer than two seconds is ended and leaves nothing behind, and the event is stored at a later try. The wait for
  the store and the last step, in which the disk takes the change, do not count for that. A command that comes meanwhile
  is refused after 0.8 seconds as before, and a release goes to the device at once. The node starts also when another
  program keeps the store busy while the recorder opens it: the fault events wait and are stored when it is free, and
  `session` of a rule in the API is `null` until then. The log says which part of the node has held the store for more
  than two seconds, or that a program outside of it has. A stop gives the recorder 15 seconds for what waits, where it
  had 12 (AIO-540).
