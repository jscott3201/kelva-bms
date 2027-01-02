---
section: Fixed
---
- Claims that end together no longer each wait a second for a store that takes more than a second for each
  change. Once they have waited for it, the store rests for a second, and a change or a look at the files
  that comes back late does not cut that short, so the releases go out meanwhile (AIO-1447).
