---
section: Changed
---
- On 64-bit ARM the node computes SHA-256 with the processor's own instructions where the processor has
  them, and in software where it does not. Every digest is the same as before (AIO-1150).
