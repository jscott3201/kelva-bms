---
section: Added
---
- The journal has an entry, `node.file_authority.changed`, at each start whose node file has another allow list, level
  table or limit of commands per minute than the start before. It has the digest of the file, and of each of the three what
  it was and what it is now: digests of the list and of the table, and the number. The node goes by none of them before the
  entry is stored, and a store that does not take it refuses the start (AIO-1029).
