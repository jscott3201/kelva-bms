---
section: Changed
---
- The design says when a fault rule goes on from its stored state if the clock is trusted only
  after the start, if its first frame fails, if the state hangs the thread that restores it, or if the
  machine paused right before the stop (AIO-685).
