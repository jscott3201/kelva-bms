---
section: Added
---
- The log says when the thread that runs the fault rules falls behind: `a scan thread fell behind`, with the number of
  frames that were lost and the longest delay. There is one line for each time that it does, when it has caught up, and
  one before that when it is behind for a minute. Frames that are lost while the machine is suspended do not count
  (AIO-661).
