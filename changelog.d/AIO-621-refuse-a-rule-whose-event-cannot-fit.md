---
section: Added
---
- The check of the configuration file refuses a fault rule when its longest possible event would not fit into an entry of
  the node journal, and names the rule, the size and the cap. So no event is refused in the middle of a fault because it is
  too long. The size is worked out from the names of the inputs and outputs, with the longest value of each. The largest
  rule of the library needs less than a third of the room (AIO-621).
