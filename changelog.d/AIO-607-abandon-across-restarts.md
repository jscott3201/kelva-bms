---
section: Fixed
---
- **Breaking (format):** A release that the device does not carry out is marked abandoned after 24 hours
  even when the node starts anew in between. Before, the day began again at every start, so a node that
  restarted more than once a day never listed the claim for a person. The claim ledger now stores how long
  the end has been under way, counted on the boot clock with the boot id, at each try and every 10 minutes
  while nothing is tried: a start in the same boot counts the time the node was down, a start in a new boot
  counts on from what was stored, and the civil clock is never read, so a clock set forward marks nothing
  early. The release is still retried after the mark (AIO-607).
