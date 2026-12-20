---
section: Added
---
- **CLI:** Add `kelva-node --check <file>`, which checks a node's configuration file and prints every
  mistake with its line and its key. It opens no store and no network, and ends with 0 for a file that is
  accepted, 1 for one that is refused and 2 when there is nothing to check. The file is TOML; a key that
  the node does not know and a missing field are refused, and the two defaults are shown (AIO-450).
