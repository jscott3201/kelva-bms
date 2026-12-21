---
section: Fixed
---
- **Breaking (format):** A release that the device does not carry out is marked abandoned after 24 hours
  even when the node starts anew in between. Before, the day began again at every start, so a node that
  restarted more than once a day never listed the claim for a person. The claim ledger now stores how long
  the end has been under way, counted on the boot clock with the boot id, at each try and about every 10
  minutes while nothing is tried, but not while the disk fails. A start in the same boot counts the time the
  node was down. A start in a new boot counts on from what was stored, so the mark may come about 10 minutes
  late beside the time the machine was off, and later after a disk failure, but never early. The civil clock
  is never read, so a clock set forward marks nothing early. The release is still retried after the mark
  (AIO-607).
