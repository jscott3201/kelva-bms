---
section: Added
---
- **CLI:** Add `kelva-node --config <file>`, which runs the node. It starts its parts in order, and the API listens
  last. On SIGTERM, SIGINT or SIGHUP it stops them in the reverse order within 4 minutes, and releases every value that
  it holds on the device. A value that somebody else wrote in the meantime stays. What could not be released is in the
  log and in the store, and the next start goes on with it. A part that fails stops the node in the same order. The
  exit code is 0 only when the node was told to stop, no value is left on the equipment, and the store knows that. A
  second SIGTERM or SIGINT, more than a second after the first signal, ends the node at once. One store takes one node,
  and the node does not run as root (AIO-451).
