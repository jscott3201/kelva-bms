---
section: Added
---
- Bring the API back after every failure, however often it fails: the node goes on with its values and starts another one on
  the same port, after a wait of a minute at most. One that hangs is given up after 30 seconds. While the disk does not
  answer or another program has the port, no API can start, and the next one comes after that. The connections of the one
  before end, and what was asked of it writes nothing any more. Before, the node stopped when the API ended, and an API that
  hung stayed away until the next start (AIO-1114).
