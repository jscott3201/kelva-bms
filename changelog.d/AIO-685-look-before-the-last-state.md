---
section: Changed
---
- At an orderly stop the node looks at its clock once more, after the last frame of the fault rules and before it stores
  their last states. When time may have been lost since the look before, or when nobody can look, none of those states is
  stored and the rules start fresh (AIO-685).
