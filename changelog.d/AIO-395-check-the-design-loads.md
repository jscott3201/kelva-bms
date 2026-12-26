---
section: Added
---
- `kelva-bench-load --check` reads its simulated devices for the whole run, by polling and by subscription, and ends with
  the exit code 1 when a value was not the one that the seed gives, a point was not read, a subscription was refused or
  had not told the last value at the end, or a class did not change as often as the mix says. The daily run of CI checks
  each design load for a minute (AIO-395).
