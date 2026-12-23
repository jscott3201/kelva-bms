---
section: Added
---
- A part of the node that keeps changing its state has at most one entry `node.part.changed` a minute in the node
  journal. It has the state that holds then, and `held_back` says how many changes were held back since the entry before
  it. The change that it tells of can be one of them. A part that ends without being asked, or is parked, has its entry
  at once. The log has every change (AIO-744).
