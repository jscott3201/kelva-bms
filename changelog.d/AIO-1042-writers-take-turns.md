---
section: Changed
---
- A command no longer waits behind the bulk work of the node: what the node has to store for it goes ahead of all else,
  and waits for one change that is under way at most. When the node store is busy for longer than 0.8 seconds the
  command is refused with `storage_failed`, and `retry_after_s` is 1: the next command is tried at once, where the
  node took none for a second or more before. When the store is slow, the claims that are due to end wait for it for
  about a second together, and then their releases go to the device. `is_recorded` is `false` until such an end is
  stored, and a restart before that can forget the release. After an error of the disk the node opens the store again
  by itself. The node moves the log of the store into the database beside its other work, and has log lines for when
  that fails or takes longer than a minute. The settings of the store keep a changed file from doing more than its
  tables do (AIO-1042).
