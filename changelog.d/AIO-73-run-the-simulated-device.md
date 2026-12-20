---
section: Added
---
- **CLI:** Add `kelva-bench-device`, which runs the simulated BACnet fan controller of the bench
  outside a test, on 127.0.0.1 only (`--port`, default 47809; `--instance`, default 1001). It prints
  its address and points, takes the commands `fail`, `recover`, `show`, `help` and `stop` on
  standard input, and stops cleanly on Ctrl+C or SIGTERM. A configuration file for the node that
  matches it ships beside it, with the level table not confirmed. The new guide page "Run the node
  against the simulated device" runs the whole thin slice by hand with both: a value, a fault on the
  stream, a command in slot 8 and its release (AIO-73).
