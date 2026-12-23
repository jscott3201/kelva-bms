---
section: Changed
---
- Say in the design notes that the API is never switched off after failures but goes on trying, when a hung service
  ends the process with its claims kept, and that what waits for the disk outlives a restarted service (AIO-756).
