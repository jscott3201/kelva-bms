---
section: Changed
---
- The gate's `rust` part splits into `lint` and `test`, which CI runs as parallel jobs.
  CI now skips the Rust or web lane when a change cannot affect it (fail-closed), runs on merges
  into `development` and daily, saves Rust caches from `development` only, pins nextest 0.9.154
  and cargo-deny 0.22.3, and stops a hung test after two minutes. See `docs/testing.md`.
