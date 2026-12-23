---
section: Changed
---
- Say in the design notes that a slow disk neither restarts the node nor counts against a service, and when the guard
  interrupts a service that holds the store's write lock (AIO-540).
