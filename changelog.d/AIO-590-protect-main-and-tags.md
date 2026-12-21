---
section: Changed
---
- CI runs the gate on every push to `main` as well as `development`, so the merge commit of a
  release has its own `CI OK`, and a pushed merge commit runs every lane. `main` and `development`
  both require `CI OK` on an up-to-date branch and refuse force pushes and deletion,
  administrators included, and a release tag (`v*`) cannot be moved or deleted. See
  `docs/testing.md` (AIO-590).
