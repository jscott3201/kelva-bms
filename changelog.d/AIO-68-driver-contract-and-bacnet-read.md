---
section: Added
---
- `kelva-drivers` has revision 1 of the driver contract and a BACnet driver that reads one device by
  polling. The contract has three separate halves: read, write and diagnose. The write half and the
  tools of the diagnose half are declared and answer that the driver does not offer them, so nothing
  writes to a device. A device that misses three requests in a row takes all its points down with the
  reason, and each is ok again only after a read of its own. So does a device that answers under
  another identity, a link that fails and a driver that stops. A driver that fails starts again after
  a wait that grows to a minute. Every call to a device names its cause in a bounded exchange log.
  `kelva-points` takes what a driver reports into the latest-value table, and a number in another unit
  than its point's is bad (AIO-68).
