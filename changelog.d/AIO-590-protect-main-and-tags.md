---
section: Changed
---
- CI runs the gate on every push to `main` as well as `development`, so the commit a release merge
  leaves on `main` has its own `CI OK`, and a pushed merge commit runs every lane. `main` and
  `development` both take a change only through a pull request, require `CI OK` on an up-to-date
  branch and refuse force pushes and deletion,
  and a release tag (`v*`) cannot be moved or deleted. While these settings stand they bind
  everyone, the owner's account included. See `docs/testing.md` (AIO-590).
