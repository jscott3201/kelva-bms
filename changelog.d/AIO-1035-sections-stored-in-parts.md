---
section: Changed
---
- **Breaking (format):** The node store keeps each section of the site configuration in parts. A change of one point or one
  grant stores only the part that it is in, at any size of the site, and not its whole section again. What is read is the
  whole section, or an error that names the part, its section and the site revision. The digests of the sections and of the
  site revisions are other ones than in v0.2 for the same site. This version refuses a store of v0.2, and v0.2 refuses one
  of this version. Neither changes anything in it. "Migration notes" has the steps (AIO-1035).
