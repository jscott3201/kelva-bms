---
section: Changed
---
- Say in the design notes what a start of the node does, from v0.6, with a claim whose release may have reached the
  device before a crash: a released value is not written again unless its source asks for it, and a claim that was
  accepted and not sent yet is still sent (AIO-1284).
