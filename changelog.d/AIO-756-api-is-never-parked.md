---
section: Changed
---
- Say in the design notes that the API is never switched off after failures but goes on trying, that a frozen service
  is replaced and never stops automation, and that what waits for the disk outlives a restarted service. A request that
  was given up can command nothing later and can be sent again, and schedules hold their values when a service fails
  (AIO-756).
