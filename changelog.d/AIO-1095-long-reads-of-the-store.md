---
section: Added
---
- The node's log has a line when a part of the node reads the store for more than five seconds, with the name of that
  part. The store's own log file grows for as long as such a reading goes on. Each one has one line, also when it is over
  before the node looks, which it does once a second. Of those that end between two looks, the last 32 have one (AIO-1095).
