---
section: Added
---
- The node tells systemd when it runs, and sends it a sign of life every second for as long as every part makes progress that
  it cannot go on without. A part that hangs, and a hang of what watches the parts, end these signs, so systemd can end a node
  that does not end itself. A start and a stop ask for the time that they need, so that systemd does not cut them off while
  values are released. A start that hangs at the clock of the system now says so, and no longer blames the disk (AIO-667).
