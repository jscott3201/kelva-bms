---
section: Fixed
---
- **BACnet:** When a link no longer receives, a write or a release that waits to be sent ends at once, and no longer
  only when its turn at the pace of the network comes. In the driver's own record a request under way, of a regular
  read, a read on request or an inventory, then says that the link failed, and no longer that it was given up or that
  the device refused it (AIO-492).
