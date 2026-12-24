---
section: Changed
---
- Write one journal entry an hour, and no longer one a minute, for a service that the node replaces again and again because
  the disk hangs. That begins with the fourth time in an hour, and each entry has the number of changes that were held back.
  A failure that counts for parking never waits for that hour. The state writer is no longer parked for a disk that holds it
  up, and the API is not reported as stalled for a time in which the whole runtime of the node did nothing (AIO-1114).
