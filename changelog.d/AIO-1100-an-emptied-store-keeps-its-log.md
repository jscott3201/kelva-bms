---
section: Fixed
---
- When somebody emptied the file of the store while the node ran, everything that was stored could be lost at the next look
  into it, such as at a restart of the API. The node now leaves the log beside the file alone, and writes back what is in it
  when it stops (AIO-1100).
