---
section: Migration notes
---
- The node no longer starts with two kinds of node file. Run the `kelva-node --check` of this build on yours: each
  finding names the line. One kind has a `range` with the ends of a type of number in it, such as `[-3.4e38, 3.4e38]`,
  because some controllers report these as the limits of a point that has none. Write the lowest and the highest value
  that the point can really have. A value outside them counts as bad. The other kind has a `name`, a
  `device_fault_reason` or a `confirmed_by` that looks empty, because all its letters are fillers of the Korean script,
  such as U+3164. Write a text that people can see (AIO-1029).
