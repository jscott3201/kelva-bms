---
section: Fixed
---
- **BACnet:** When a link no longer receives, each call under way ends at once, and its record says that the link
  failed. Before, a regular read was recorded as given up, a call that waited for its turn ended only when that came,
  and an inventory could end as if the device had refused it (AIO-492).
