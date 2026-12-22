---
section: Added
---
- The release procedure is written down in `docs/release.md`: a preparation branch, the changelog
  assembled from its fragments, the release pull request into `main` merged with a merge commit, the
  ARM64 run and the tag on that merge commit, and `main` brought back into `development`. A tag is
  `vX.Y.Z`, the version in `Cargo.toml`, and a candidate's `vX.Y.Z-rc.N`; `v0.1` and its section stay
  as they are. `python3 scripts/changelog.py assemble --version X.Y.Z` writes the release's section
  and deletes the fragments it took, or with `--output` writes the result to a file and changes
  nothing. It refuses a version in another form, one that `Cargo.toml` does not name and one that is
  not newer than every section, and a write that fails leaves the changelog as it was.
  `check --no-fragments --version X.Y.Z`, the last check before a tag, fails while a fragment is left
  or while `Cargo.toml` or the newest section names another version. The gate runs the script's own
  tests (AIO-596).
