---
section: Fixed
---
- When a fault rule had just given a new answer, the state of the event log could say for a moment that every event was
  stored, while the newest one was not. The answer and the count of the events that wait now change together (AIO-1146).
