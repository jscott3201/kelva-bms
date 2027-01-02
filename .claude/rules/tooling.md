---
paths:
  - ".github/**"
  - ".agents/**"
  - "scripts/**"
  - "Cargo.toml"
  - "deny.toml"
  - "Cargo.lock"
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
- Release builds unwind (`panic = "unwind"` in the root `Cargo.toml`): never set `panic = "abort"`. With
  abort, a fault that the supervisor contains becomes a node restart
  (`supervision-recovery.md`).
- A list or a budget that only our own scripts read is JSON, with a refusal of a key that is there twice,
  which Python's `json` accepts
  (`data-and-service-patterns.md`, "File formats").
- `deny.toml` is widened only under an issue. A failing gate is fixed at its cause.
- `cargo deny` refuses an unsound crate at any depth, an unmaintained one only where a crate of ours
  names it. A reviewer of a pull request that adds a crate reads the unmaintained ones at any depth,
  with this command in bash or zsh, run from the root. It leaves `deny.toml` as it is. It prints
  `advisories ok` when there is none and `advisories FAILED` under the ones it lists; a run that prints
  neither did not look:
  `grep '^unmaintained = ' deny.toml && cargo deny --locked --config <(sed 's/^unmaintained = .*/unmaintained = "all"/' deny.toml) check advisories`

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.11.4 Update | The release workflow: signed manifests, the rebuild job, provenance and the immutable release | `releases-and-channels.md` |
