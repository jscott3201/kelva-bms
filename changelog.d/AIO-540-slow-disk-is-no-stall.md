---
section: Changed
---
- Say in the design notes that a slow commit neither restarts the node nor trips the guard, and when the guard interrupts
  a service that holds the store's write lock (AIO-540).
