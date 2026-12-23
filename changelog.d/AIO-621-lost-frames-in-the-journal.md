---
section: Added
---
- The node journal has an entry `runtime.scan.overran` when a thread that runs the fault rules has lost frames: when it
  has caught up, and also when it has been behind for a minute. Each thread has at most one entry a minute, and what the
  disk does not take goes into the next one. An entry `node.part.changed` says that it is late only when it waited while
  the disk refused one before it. The body of each kind of entry has a schema that is checked in (AIO-621).
