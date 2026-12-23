---
section: Changed
---
- **API:** What has ended or was given up commands nothing any more. A command that the node has not begun when its API
  is over sends nothing, also when it waits in the line or comes free during a stop. The ledger and the log have it as
  refused by the new rule `part_ended`. Its caller may get `outcome_unknown` or no answer, and can safely send the same
  command with the same key again once the API runs. A release always goes through (AIO-1111).
