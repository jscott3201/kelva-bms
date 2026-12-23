---
section: Changed
---
- **API:** What has ended or was given up commands nothing any more. A command that the node has not begun when its API
  is over is refused with the new code `part_ended` (503) and sends nothing, also when it waits in the line or comes free
  during a stop. The same command with the same key is carried out once the API runs again. A release always goes
  through (AIO-1111).
