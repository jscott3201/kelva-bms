---
section: Fixed
---
- **API:** While the node runs, a repeat of a command with the same key and the same body is answered from its open
  claim at once. It no longer waits behind a slow device's write or counts for the minute, so the caller can always
  learn the id of a write that may be in force. Another body under the key still waits, counts and is refused with
  `key_of_another_request`. While the node stops, a repeat is refused as any command is (AIO-582).
