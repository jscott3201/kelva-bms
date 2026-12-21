---
section: Migration notes
---
- The claim ledger table `points_claim` has three new columns. A node store written by v0.1 is refused at
  start as a ledger of another shape: the node does not start, and nothing is sent. v0.1 ran the simulated
  building only. Release its claims with v0.1, then move its store file away, with its `-wal` and `-shm`
  files, before the first start of this build. Everything the file holds goes with it: the claims that
  ended, with their history, and the fault events (`faults_event`). This build does not read the moved file,
  so keep it only to look back. A value that is still in a slot then is listed as an orphan for a person
  (AIO-607).
