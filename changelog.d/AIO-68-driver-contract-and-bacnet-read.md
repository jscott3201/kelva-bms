---
section: Added
---
- `kelva-drivers` has revision 1 of the driver contract and a BACnet driver that reads one device by
  polling. The contract has three separate halves: read, write and diagnose. The write half and the
  tools of the diagnose half are declared and answer that the driver does not offer them, so nothing
  writes to a device. A device that misses three requests in a row takes all its points down with the
  reason, and each is ok again only after a read of its own. So does a device that answers under
  another identity, a link that fails and a driver that stops. A point that a device never answers
  for goes down alone, and the others are read as before. The health names the device that was found
  in the place of another and counts how often that happened, whichever call found it. Such a device
  stays replaced until the one that was configured answers a regular read itself that began after
  that. The values of a read that takes several requests count only if the configured device was there
  at its beginning and at its end. The write half tells whether a write may go to a device, and says no
  while none of its points is collected. A driver that fails, or whose link hears nothing any more,
  starts again after a wait that grows to a minute. One that is stopped ends the calls that are under
  way. Every call to a device names its cause in a bounded exchange log, and no caller holds up the
  regular reads for long. `kelva-points` takes what a driver reports into the latest-value table. Where
  a point declares a unit, a number is bad when its device gives another one or none, or when the
  driver does not ask for the unit of that value (AIO-68).
