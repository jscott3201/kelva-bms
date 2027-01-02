# Changelog fragments

Every change to behaviour, a surface (API, configuration, file format, command line) or a
published claim adds one file here in the same pull request, instead of editing `CHANGELOG.md`.
Skip internal refactors and test-only changes.

An entry says what holds from this version on, never what is planned. So a pull request that only
changes path rules, the list of the design notes or the roadmap adds none:
what they settle gets its entry when it is built. Where a change builds something and also plans more, the entry says only what is built. The
highlights of a release end with one line that points to the roadmap and to the guide's page
"How Kelva works".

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

Check with `python3 scripts/changelog.py check`; the gate runs it.

Nobody edits `CHANGELOG.md` by hand, apart from a release's highlights and the bullet of a change
that comes after its section is assembled ([`docs/release.md`](../docs/release.md), "A late
change"), which a reviewer checks against these rules. When a release is prepared,
`python3 scripts/changelog.py assemble --version X.Y.Z` writes its section,
`## [X.Y.Z] - YYYY-MM-DD`, right under an empty `## [Unreleased]`, and deletes the fragments it
took. Each bullet goes in as it is written: under one `###` heading for each section, in the order
listed above, by issue number, then those without an issue by file name. With `--output <file>`
it writes the result to that file and changes nothing else, so that it can be read first. Before
the release is tagged, `check --no-fragments --version X.Y.Z` fails while any fragment is left,
or while `Cargo.toml`, the newest section or a clone line of the README or the guide names another
version. The steps are in
[`docs/release.md`](../docs/release.md).
