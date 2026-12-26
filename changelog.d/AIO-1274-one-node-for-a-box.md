---
section: Changed
---
- The supervision note, the lifecycle note and the threat model say that from v0.6 only one node of a box reaches real equipment.
  It takes a lock for the whole box before it opens its store, and a second node with a copied configuration is refused, also
  while the first restarts (AIO-1274).
