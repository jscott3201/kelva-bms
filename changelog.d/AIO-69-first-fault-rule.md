---
section: Added
---
- The runtime runs its first fault rule of the library, AHU-0039, on a fixed clock and behind an input
  gate. Each frame gives fault, clear, or not evaluated with one reason: a rule whose input is missing,
  stale or reported faulty is never shown as clear, and a rule that lost time starts fresh. (AIO-69)
