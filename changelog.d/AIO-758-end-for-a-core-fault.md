---
section: Changed
---
- The node ends itself at once with the new exit code 3 when it cannot go on: when the driver, command authority, the
  collection or a scan thread hangs for 10 seconds, when one of the last three fails, and when a stop does not come to
  its end. Its values stay on the equipment, and the next start takes care of them, so let your service manager start
  the node again after exit code 3. The event recorder, the loader and the API may be silent for 30 seconds, and the
  node only reports it then. A part that hangs no longer holds up a stop that you asked for. A BACnet/IP port that
  takes the system longer than 10 seconds to open is `down`, and the node tries it again. An inventory that gets no
  list of objects, because the list took too long, gives that as its reason and not that the device did not answer
  (AIO-758).
