---
section: Added
---
- The gate's web part checks the npm licences of the web workspace and the guide. Every package
  must pass the licence list in `deny.toml`, except a build-only tool named in
  `npm-licences.toml` with its reason, which may also be under 0BSD, BlueOak-1.0.0, MPL-2.0,
  LGPL-3.0-or-later or CC-BY-4.0. A build with source maps, written outside `dist/`, refutes a
  build-only claim for any package whose code it holds. An unreadable lockfile fails (AIO-606).
