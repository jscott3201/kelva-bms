---
section: Added
---
- Keep the site's configuration as one stream of numbered revisions that are never written over:
  each has a digest for every section and one over all of them, and a revision that somebody altered
  in the store is reported instead of read. Not noticed yet, until the node journal has an entry for
  each: a last revision that is removed together with its count, and digests that somebody works out
  again. A changed grant, role or allow-list entry always counts as a change of authority. Nothing
  in the node publishes a revision yet (AIO-110).
