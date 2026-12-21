---
section: Changed
---
- The node's test suites give the same answer when the gate runs as root, as in a container: each
  test that starts the node starts it as user 65534 with no supplementary group, and a new test
  proves that the node, started as root, ends with 1 and opens no store. The gate's closing report
  says whether that refusal was tested, which it is only when the gate runs as root. See
  `docs/testing.md` (AIO-584).
