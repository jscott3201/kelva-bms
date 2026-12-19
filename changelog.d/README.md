# Changelog fragments

Every change to behaviour, a surface (API, configuration, file format, command line) or a
published claim adds one file here in the same pull request, instead of editing `CHANGELOG.md`.
Skip internal refactors and test-only changes.

Name it `AIO-<n>-<short-slug>.md` after the Linear issue it closes, or `<short-slug>.md` when
there is no issue. Lowercase letters, digits and hyphens.

```markdown
---
section: Added
---
- **API:** Add the latest-value read for one point (AIO-72).
```

Choose one section: `Migration notes`, `Security`, `Added`, `Changed`, `Deprecated`, `Removed`,
`Fixed`. Write one bullet starting with `- `, indent continuation lines two spaces, and cite the
issue as `(AIO-n)` when the file name carries one.

Start the bullet with a marker when one applies: `**Breaking (API):**`, `**Breaking (format):**`,
`**Breaking (config):**`, `**CLI:**`, `**API:**`. Every breaking change also adds an
`AIO-<n>-<slug>-migration.md` fragment under `Migration notes` that says who is affected and what
to change.

Check with `python3 scripts/changelog.py check`. Fragments are assembled into `CHANGELOG.md` at
release preparation; nobody edits `[Unreleased]` by hand.
