---
section: Fixed
---
- A fault rule whose engine answers with more or fewer outputs than its program has, or with an output
  of another type than at load, now gives a refused frame that names the output and what came, and the
  next frame starts fresh. Before, the runtime could read such an answer in part, even as a clear
  answer, or panic the scan thread and stop the node. The workspace lints now also refuse `expect`,
  `panic!` and `unreachable!` outside tests, and each production site that stays says why (AIO-586).
