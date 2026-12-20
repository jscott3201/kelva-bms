---
section: Added
---
- The BACnet driver can write one value to a priority slot of a device, and empty that slot again. Nothing in
  the node orders it to yet: that comes with the ledger of claims. The slot is read right before each request
  and after it, together with who the device is. A value of another system is never written over and never
  released, a write without an answer is never sent again, and another device at the address gets neither a
  write nor a release. An order has the device for itself from its first step to its last, and waits for one
  call of the regular reads or of an inventory at most. The report says whether the request was sent, what the
  device answered and what was read after it, each by itself (AIO-71).
