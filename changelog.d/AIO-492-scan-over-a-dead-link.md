---
section: Fixed
---
- **BACnet:** A scan whose link fails while it runs ends at once with "the network link failed". It used to end
  with an empty list, as if no device were there, or with only the devices that it had found by then (AIO-492).
