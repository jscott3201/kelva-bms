---
paths:
  - ".github/**"
  - ".agents/**"
  - "scripts/**"
  - "Cargo.toml"
  - "deny.toml"
  - "rust-toolchain.toml"
  - ".config/**"
---

# The gate, CI and the workspace manifests

Source: `AGENTS.md`, [`docs/testing.md`](../../docs/testing.md) and the owner decisions recorded on
them.

- `.agents/gate.sh` is the single source of the build, lint and test commands. CI calls it; the
  workflow only chooses the part. Do not restate its commands elsewhere.
- One required status, `CI OK`. Actions pinned by full commit SHA with the tag in a trailing
  comment.
- The toolchain is the highest channel among the pinned dependencies.
- `deny.toml` is widened only under an issue. A failing gate is fixed at its cause.
