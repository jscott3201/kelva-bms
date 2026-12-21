---
section: Fixed
---
- **API:** A command repeated with the same key and the same body while its claim is open is answered with that
  claim at once. It no longer waits behind a slow device's write or counts for the minute, so the caller can
  always learn the id of a write that may be in force. Another body under the key still waits and counts, and is
  refused with `key_of_another_request` (AIO-582).
