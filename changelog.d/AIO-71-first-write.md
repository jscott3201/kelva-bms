---
section: Added
---
- The node can write one value to a BACnet device for a person, and end that write. Every request becomes a
  claim in a ledger in the node store, with who asked, why, the value, the slot and the end, and is on the
  disk before anything is sent. Only points on a list can be written, only at the operator's level, and only
  once a person has confirmed the level table of the site. The slot is read right before each request and
  after it, together with who the device is. A value of another system is never written over and never
  released, a write without an answer is never sent again, and another device at the address gets neither a
  write nor a release. What came of a write is what was read back: applied, shadowed by a stronger slot,
  refused, failed, or not known yet. A write ends by itself after four hours, or after the time that was
  asked for and seven days at most, by a clock that no time sync moves. It is over only once its slot was read
  without its value and nothing that was sent for it can still land. An end waits for the disk for one second
  at most. The end of a claim that a person releases is on the disk before the device is asked for anything
  new, however many requests wait, and writes that wait take no place from a release. After a restart every claim that is not over is compared with its slot before anything new is
  written to it. One claim in the ledger that cannot be read keeps no other from its end: it is listed for a
  person, and nothing new is written to its point. Values in the node's slots without a claim are listed and
  left alone. An order has the device for itself from its first step to its last, and waits for one call of the
  regular reads or of an inventory at most. Nothing offers this to a person yet: the API and the settings file
  follow (AIO-71).
