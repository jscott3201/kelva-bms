---
section: Added
---
- **CLI:** Add `kelva-bench-device`, which runs the simulated BACnet fan controller of the bench
  outside a test (`--port`, default 47809; `--instance`, default 1001). It binds 127.0.0.1 and
  answers only what this machine sends there. It prints its address and points, takes the commands
  `fail`, `recover`, `show`, `help` and `stop` on standard input, and stops cleanly on Ctrl+C or
  SIGTERM; a second signal ends it at once with 1, as it does the node. An output that nobody reads
  holds up neither the device nor its stop, and a device that ends by itself ends the program with
  1. A configuration file for the node that matches it ships beside it, with the level table not
  confirmed and the store left for the person to place. The new guide page "Run the node
  against the simulated device" runs the whole thin slice by hand with both: a value, a fault on the
  stream, a command in slot 8 and its release (AIO-73).
