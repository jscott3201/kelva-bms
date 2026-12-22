---
section: Changed
---
- Say in the design notes that a battery-backed clock is trusted only when the clock chip itself agrees
  with the system clock, with 30 minutes of room for drift. A board without a battery is then not
  trusted after a loss of power, and a site without a time server keeps its trust (AIO-83).
