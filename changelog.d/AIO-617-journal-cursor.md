---
section: Added
---
- **CLI:** `kelva id new` takes the prefix `jn`, a journal, and the help lists it. The next start of a node gives the
  journal in its store such an id, in the new table `base_journal_identity`, and every later start keeps it. Inside
  the node the journal can be followed from the last entry that was read: a place in another journal is refused, and
  a damaged entry is named and holds back no other. No API or page shows the journal yet (AIO-617).
