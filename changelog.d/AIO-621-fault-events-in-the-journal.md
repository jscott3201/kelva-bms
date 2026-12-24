---
section: Changed
---
- **Breaking (format):** Each fault event is an entry `faults.rule.answered` of the node journal, in one order with all
  that the node records, and says whether it was recorded late. The table `faults_event` is gone, and
  `faults_newest_event` names the newest event of each rule and equipment. The `sequence` of an event is the number of
  its entry, so numbers are left out between events. An event on a damaged page of the store no longer keeps a client
  from those behind it, and one that is too long for the journal is given up with a line in the log (AIO-621).
