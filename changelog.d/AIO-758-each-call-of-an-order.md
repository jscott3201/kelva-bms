---
section: Changed
---
- The node notices sooner that a write or a release hangs. It goes by each call to the device, which may take 15 seconds,
  and no longer by the whole order. A part that hangs in a call is `stalled` after about 25 seconds and not after 116. A
  slow device still makes no part `stalled`, and neither does a disk that refuses several records in a row (AIO-758).
