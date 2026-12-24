---
section: Added
---
- Start the event recorder again in place when it panics, hangs or ends, with the fault events that waited: each of
  them is stored once, and the fault rules and the claims go on. A fourth failure in ten minutes parks it, and so does a
  second change in ten minutes that held the store for more than two seconds by its own doing. A slow disk is no such
  failure: the recorder waits up to a minute before it tries again, so a fault event can reach the store that much later.
  Only when a call to the disk takes longer than thirty seconds is the recorder replaced, after a wait that doubles each
  time, up to a minute, and that does not count for the four (AIO-1115).
