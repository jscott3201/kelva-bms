---
section: Added
---
- **API:** one command for one point, `POST /api/v0/points/{id}/commands`, through the claim ledger: a value at the
  Operator level for a time, 4 hours unless it says otherwise. The answer is the claim with what was read back from
  the device. That a write was refused, that it failed and that nobody knows are three different answers, with
  `sent_to_device`, and none of them is a success. A command needs an `Idempotency-Key`, and the same key never
  writes twice, also after a time-out or a restart. `GET /api/v0/claims/{id}` gives a claim as it stands, and
  `POST /api/v0/claims/{id}/release` ends one. The node takes 30 commands in a minute unless it is told otherwise, and
  at most 8 wait for their turn. No limit on commands holds a release back. Nobody checks the name of the person yet,
  so this is for the simulator (AIO-72).
