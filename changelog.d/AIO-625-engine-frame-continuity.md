---
section: Changed
---
- **API:** A run that begins after a late frame, when no frame was missed between, now says that it began
  because of `frame_late`. It said `frame_missed`. The node now judges whether a frame follows the one before
  it with the engine's own tracker, `oce-cadence`, in place of a stand-in. What a fault rule answers, and
  when, is as before. A rule whose clock leaves the engine's cadence stops until the node starts again: each
  frame says so, and the log says it once (AIO-625).
