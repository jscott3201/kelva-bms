---
section: Added
---
- **CLI:** Add `kelva-node --config <file>`, which runs the node. It starts its parts in order, and the API listens
  last. On SIGTERM or SIGINT it stops them in the reverse order within a minute, and releases every value that it
  holds on the device. A value that somebody else wrote in the meantime stays. What could not be released is in the
  log and in the store, and the next start goes on with it. A part that fails stops the node in the same order. The
  exit code is 0 only after a stop in order. A second signal ends the node at once. One store takes one node, and the
  node does not run as root (AIO-451).
