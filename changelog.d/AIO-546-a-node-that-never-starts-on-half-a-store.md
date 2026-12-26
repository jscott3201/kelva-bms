---
section: Changed
---
- The updater note closes the last ways in which a failure of the updater could leave the node down, or start it on a store that is
  half moved: the file that holds the node back is on the disk, and a return also releases an older command that got a new value during the
  update (AIO-546).
