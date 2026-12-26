---
section: Changed
---
- The supervision note, the lifecycle note and the threat model say that from v0.6 only one node of a box reaches real equipment.
  It takes a lock for the whole box before it opens its store. The lock names that store, and a second node with a copied
  configuration is refused until a person empties the file, also while the first is down (AIO-1274).
