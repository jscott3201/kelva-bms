---
section: Fixed
---
- A point that is disabled and enabled again while its device is lost or replaced reads down, with
  the driver's reason and the time of the loss, and no longer never read. The latest-value table
  keeps a point's newest down mark while it is disabled, takes one that comes then, takes one found
  before the enabling that comes after it, and drops it when the device answers, even with a value
  the table does not take in (AIO-594).
