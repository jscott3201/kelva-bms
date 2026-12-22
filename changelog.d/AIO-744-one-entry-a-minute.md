---
section: Added
---
- A part of the node that keeps changing its state has at most one entry `node.part.changed` a minute in the node
  journal. It has the state that holds then, and `held_back` counts the changes since the entry before it that have none.
  A part that ends without being asked has its entry at once. The log has every change (AIO-744).
