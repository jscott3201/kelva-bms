---
section: Changed
---
- The API has threads of its own. However many requests it gets, and even when each of its threads hangs, the node goes
  on reading the equipment, ends each write on time and stops when it is asked to. When the API has done nothing for
  30 seconds, the log says so, and that a restart of the node brings it back (AIO-539).
