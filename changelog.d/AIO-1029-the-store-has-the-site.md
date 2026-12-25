---
section: Changed
---
- The node publishes the site in its configuration file as a numbered site revision in the store, and runs by that. A start
  with the same site publishes nothing. An edited file gives the next revision, and the log says what has changed and
  which revision is in force. A time zone that somebody else than the file has set stays, and a file without `time_zone`
  leaves the site the one that it has (AIO-1029).
