---
section: Changed
---
- **API:** The first run on time after a late frame now says that it began because of `frame_late`. It said
  `frame_missed`, although no frame was missed between the two. The node now judges whether a frame follows
  the one before it with the engine's own tracker, `oce-cadence`, in place of a stand-in. What a fault rule
  answers, and when, is as before. A rule whose clock leaves the engine's cadence stops, each frame says why,
  and the log says so once (AIO-625).
