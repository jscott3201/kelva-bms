---
section: Changed
---
- After a restart of the machine, the node waits up to 2 minutes for a time service to set the clock before it decides
  how much time a write from before still has. Until then it leaves such a value on the device, and a new write or a
  release goes ahead as always. So far it released every such value at once when the clock was not right yet (AIO-83).
