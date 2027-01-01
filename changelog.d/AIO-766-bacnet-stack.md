---
section: Fixed
---
- **BACnet:** With a newer commit of the BACnet stack, a passing error of the network socket no longer makes the node
  open its link again. A long answer that a device sends in several parts at once no longer stalls the read. An
  announcement in the name of a device that it can take no request no longer costs a read while the device answers
  (AIO-766).
