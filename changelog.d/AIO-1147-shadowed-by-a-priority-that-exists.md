---
section: Fixed
---
- **API:** A claim whose row in the store says that it is shadowed by a priority outside 1 to 16 is a claim that cannot
  be read (`unreadable_claim`). Before, the API answered with that number, which BACnet does not have. Only a damaged or
  altered store has such a row (AIO-1147).
