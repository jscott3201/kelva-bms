---
section: Added
---
- **API:** `run.began_because` of a fault event can be `restored`, and so can `run_cause` of its entry in the journal: the
  rule goes on with what it remembered before a short stop of the node. No rule does that yet, so neither says it (AIO-685).
