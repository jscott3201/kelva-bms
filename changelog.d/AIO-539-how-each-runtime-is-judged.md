---
section: Changed
---
- The supervision note says how each of the two runtimes is judged: the core runtime by its heartbeat, with 10 s, and the service
  runtime by the wake-ups that run on it, with 30 s. It also says that a stop reads the health of the driver itself and
  not the copy that the log takes (AIO-539).
