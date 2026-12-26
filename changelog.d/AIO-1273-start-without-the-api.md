---
section: Changed
---
- The supervision note says that from v0.6 the node starts, keeps its claims and runs the building even when its API cannot
  open, and goes on trying the API. The start does not wait for the API, and the High alarm comes once it has not opened for
  60 s (AIO-1273).
