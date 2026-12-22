---
section: Added
---
- The node notices when one of its own parts hangs. A part that has not moved for 10 seconds is `stalled`, and `running`
  again when it goes on. A machine that slept and a slow device make no part `stalled`. Each change of a part has the
  log line `a part has changed` with `part`, `before`, `after` and `cause`, in place of the line `started`. The node
  journal has an entry of the new kind `node.part.changed` when a part hangs, goes on after that, or ends without being
  asked. Nothing is stopped or started again for a part that hangs. When what watches the parts fails, the node stops,
  and the entry of that stop names `supervisor` as the part that ended (AIO-744).
