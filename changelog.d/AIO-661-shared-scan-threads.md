---
section: Added
---
- The log says when the thread that runs the fault rules falls behind: `a scan thread fell behind`, with the number of
  frames that overran and the longest delay. There is one line for each time that it does, when it has caught up or
  after a minute. A machine that was suspended does not count as behind (AIO-661).
