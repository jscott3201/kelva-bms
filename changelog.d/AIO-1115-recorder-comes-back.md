---
section: Added
---
- Start the event recorder again in place when it panics, hangs or ends, with the fault events that waited: each of
  them is stored once, and the fault rules and the claims go on. A fourth failure in ten minutes parks it, and so does a
  second change in ten minutes that held the store for more than two seconds by its own doing. A slow disk restarts and
  parks nothing: the recorder then waits up to a minute before it tries again, so a fault event can reach the store that
  much later (AIO-1115).
