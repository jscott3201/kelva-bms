---
section: Migration notes
---
- A node file written for v0.1 needs the new `program_key` of AHU-0039 under `[rule]`. Run
  `kelva-node --check` on the file: it refuses the old key and prints the one that this build expects. Put
  that one in its place. Nothing else in the file changes (AIO-610).
