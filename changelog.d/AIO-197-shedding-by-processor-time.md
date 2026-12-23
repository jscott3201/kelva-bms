---
section: Changed
---
- The design says when busy scan threads shed fault rules, how many at a time and when they come back. A rule that overloads a thread by itself is paused before all others. It is built with the first release that runs more than one rule. (AIO-197)
