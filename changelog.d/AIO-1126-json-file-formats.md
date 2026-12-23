---
section: Changed
---
- Say in the design notes that every file whose format Kelva defines is JSON, how the node reads one that a person edited, and
  that a comment is a `note` field. The node's settings file, which is TOML today, becomes `node.json` in v0.3, the scan command
  of v0.3 prints JSON, and the bench's budget files are JSON (AIO-1126).
