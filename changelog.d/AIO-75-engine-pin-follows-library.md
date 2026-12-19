---
section: Changed
---
- The engine pin follows the library. The node takes the Open Control Library as a git dependency at
  one commit, and `ENGINE_PIN` moves from engine 0.13.0 in development back to 0.12.0
  (`2fc24871`), the engine that commit's rules are verified on. The gate fails when the two differ,
  when it cannot read the library's pin, and when an engine or library dependency is written with a
  tag, a branch or another commit, in any form a manifest allows. The check needs Python 3.11 or
  later (AIO-75).
