---
section: Changed
---
- **Breaking (format):** The first answer of a fault rule can come up to one period of the rule later after
  a start. A rule runs at a fixed place in its period, which follows from the rule and its equipment, so that
  the rules of one period do not all run in the same second. The place is the same after a restart of the node
  and with a new revision of the rule. Until the first run the API says `no_frame_yet`, as before. The 5
  minutes after which a rule without a value is `unable_to_start` count from its first run. Each fault event
  in the store has the place, in milliseconds (AIO-462).
