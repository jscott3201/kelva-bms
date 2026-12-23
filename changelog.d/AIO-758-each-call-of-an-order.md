---
section: Changed
---
- The node sees that a write or a release hangs by each call to the device, which may take 15 seconds, and not by the
  whole order. A part that hangs in a call is `stalled` after about 25 seconds. A slow device makes no part `stalled`,
  and neither does a disk that refuses several records in a row. An inventory gives up a list of objects that takes a
  device longer than 15 seconds and reads it one object at a time, so that a write does not wait for the whole list
  (AIO-758).
