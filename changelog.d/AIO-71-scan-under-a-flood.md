---
section: Fixed
---
- A BACnet scan ends after its limit also while a station announces itself without a pause, and the next
  call gets its turn. A device in whose place a scan finds another one is marked down right away. Before,
  its points could stay ok until they went stale (AIO-71).
