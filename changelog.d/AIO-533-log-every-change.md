---
section: Added
---
- The log of the node has a line for each change that it makes: a write that is accepted, refused, sent, failed,
  released or over, and a fault event that is stored, each with its ids. A reason is in it with its first 64
  characters. A device that comes and goes has one line a second at most, and `held_back` counts the rest. `address` in
  `[api]` may have port 0 for any free port, and the new line `the API listens` has the address before the API answers
  anybody. The line `the node runs` no longer has it. The lines `network` and `device` name their id in `network` and
  `device`, which was `id`. The line of a write that is refused because its device is off loopback names the point and
  no longer the device (AIO-533).
