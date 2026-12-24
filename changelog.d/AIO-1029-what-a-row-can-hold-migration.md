---
section: Migration notes
---
- A node file can have a `range` with the ends of a type of number in it, such as `[-3.4e38, 3.4e38]`, because some
  controllers report these as the limits of a point that has none. The node no longer starts with such a file. Run
  the `kelva-node --check` of this build on it: each finding names the line. Write the lowest and the highest value
  that the point can really have. A value outside them counts as bad (AIO-1029).
