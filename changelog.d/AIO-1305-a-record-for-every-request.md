---
section: Changed
---
- The driver's exchange log has one record for every BACnet request that the node makes, with its cause, its size, its
  round trip and how it ended, beside the record of the call that it was made for. A write that may have gone out
  is never shown as not sent. The log keeps the last 20,000 records in place of 10,000, and the driver counts a record
  that it could not keep (AIO-1305).
