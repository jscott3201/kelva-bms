---
section: Added
---
- **CLI:** `kelva-node --check` also says what a start with the file would change of the site, in the words that the log of
  the start has. It ends with 1 when the site or the store would refuse the start, with the reason and what to do. It reads
  the store beside a node that runs and changes nothing that is stored. Run it as the user that runs the node or as root: any
  other user learns that it has not looked into the store. When the file of the store is empty or gone and its log is still
  there, the check says that no node may start with it. It reads only the site: it does not compare the allow list, the
  level table and the commands per minute, and does not see damage elsewhere in the store (AIO-1029).
