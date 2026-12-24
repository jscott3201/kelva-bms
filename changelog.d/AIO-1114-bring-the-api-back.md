---
section: Added
---
- Bring the API back after every failure, however often it fails: another one takes its place within a minute, on the same
  port, and the node goes on with its values meanwhile. A request that was asked of the one before writes nothing any more.
  Before, the node stopped when the API ended, and an API that hung stayed away until the next start (AIO-1114).
