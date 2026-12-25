---
section: Added
---
- **CLI:** `kelva-node --check` also says what a start with the file would change of the site, in the words that the log of
  the start has. It ends with 1 when the site or the store would refuse the start, with the reason and what to do. It reads
  the store beside a node that runs and changes nothing in it. Run it as the user that runs the node or as root: any other
  user learns that it has not looked into the store. It does not compare the allow list, the level table and the commands
  per minute (AIO-1029).
