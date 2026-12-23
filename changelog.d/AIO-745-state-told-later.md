---
section: Added
---
- When the disk does not take an entry `node.part.changed`, the node writes another one a minute later, with the state
  that the part has then, until the journal has it. `before` goes on from the entry of the part that is stored, and
  `held_back` also counts the changes that a refused entry was to have, but never the end of a part. The log says once
  that the journal misses a change of a part, and once that it has the state again (AIO-745).
