---
section: Security
---
- The node writes only to devices on the loopback interface, such as the simulated one. A command to a point on any
  other device is refused with `not_on_loopback` and logged, and no setting turns that off. Such a device is read as
  before. A claim whose device is no longer on loopback stays open and is named in the log at the start. The node
  releases it once the device is on loopback again (AIO-536).
