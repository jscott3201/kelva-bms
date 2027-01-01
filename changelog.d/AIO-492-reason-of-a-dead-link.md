---
section: Changed
---
- **BACnet:** When a link no longer receives, the failure of its network says why, for example that its transport
  stopped receiving by itself. A regular read that was under way is recorded as one whose link failed, and no longer
  as one that was given up (AIO-492).
