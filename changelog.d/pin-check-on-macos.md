---
section: Fixed
---
- The gate's engine pin check passes on macOS. It compared a line count as text, and macOS pads
  that count with spaces, so a correct `ENGINE_PIN` was refused.
