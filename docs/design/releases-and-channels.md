# Kelva design note: releases, channels and choosing a version

Status: accepted by the owner on 2026-12-20, all six owner questions answered as recommended. Design only: nothing
here is built. It builds on [`node-lifecycle-security.md`](node-lifecycle-security.md) ("Signed updates and the
update path") and [`node-updater.md`](node-updater.md) and reopens neither: releases stay signed keylessly with
Sigstore, the node updater does the check that counts, and no older build ever installs. Where this note and those
two differ on the release workflow, the manifest, the index, channels or the update screens, this note wins; on the
updater's acts, the updater note wins. The certificate tooling that shares the `kelva` tool with it is in
`certificate-tooling.md`.

## Summary

A person picks a version on a laptop, the `kelva` tool proves it with the same code the box will use, and the box
installs a Debian package that is already proven. Later updates follow one flow of six stages, **Find, Get, Verify,
Preflight, Apply, Watch**, on the web workspace, the `kelva` tool and the console screen, over the accepted updater.

- **One release workflow** on GitHub-hosted runners builds every artefact from one tag, rebuilds the node binaries
  on a fresh runner and stops unless they match, signs one manifest, attests provenance and publishes an immutable
  GitHub release. The identity check binds the signing certificate's tag to the manifest's version.
- **Two channels before 1.0**, `stable` and `candidate`, listed in a signed index that expires after 14 days, so a
  frozen or withheld list shows as stale.
- **Sigstore's trusted root stays current without a visit:** each update file carries Sigstore's TUF metadata, and
  the updater walks its root chain offline from a root the package ships.
- **A site far behind catches up in one switch:** until 1.0 every build carries every store conversion since
  v0.12.
- **Automatic updates are off by default** and go at most as far as security patch releases of the running minor
  version, in the update window, on an all-same preflight.
- **The package comes from the GitHub release only** in the first release; an apt repository may follow.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| Releases signed keylessly in CI with Sigstore, checked offline against a packaged root; no long-lived signing key (lifecycle note, question 4) | The manifest is the one signed object. No repository key, no GPG |
| No older version installs; newest-wins replaces TUF's replay protection | Applies from the first installed build on. A first install may pick any version (question 3 below) |
| The updater: package-owned, no network, fixed request grammar; stage, preflight, switch, window, return, rollback ([`node-updater.md`](node-updater.md)) | Unchanged. The stage act also takes the Sigstore TUF snapshot (below) |
| Update check off by default, no identifier, signed metadata only, at most daily (lifecycle note, question 8) | The check reads the signed index |
| Unattended updates need an update window and an all-same preflight, never during a demand response event, a tripped stop switch or an Emergency claim | Automatic apply adds a version rule on top (question 5) |
| Stage and apply are the Administrator's "Restore and update" right with a fresh sign-in; remote needs an owner Administrator with a fresh second factor; restore and rollback are local only | Unchanged on every surface |
| Terminal screens: no equipment writes, a plain twin for every screen ([`terminal-screens.md`](terminal-screens.md)) | Update acts stay off screens too, with one exception before any site data exists |
| Only the latest release is supported until 1.0 | Older versions are marked "not supported" wherever they are offered |
| One forward store conversion per release from the first release at a real site ([`configuration-identity.md`](configuration-identity.md), question 7) | Each release still adds one; until 1.0 each build keeps them all (question 4) |

## The release workflow

`release.yml`, started by a release tag, does these steps in order:

1. **Tag.** Only the owner may create `v*` tags, and a tag ruleset forbids moving or deleting them (AIO-590).
2. **Approve.** The job waits in the protected environment `release` for the owner's approval (decided). Nothing
   else may use that environment.
3. **Build** on GitHub-hosted runners only, x86\_64 and arm64 natively: `--locked`, the toolchain from
   `rust-toolchain.toml`, the web workspace from its lockfile with install scripts off, `SOURCE_DATE_EPOCH` from the
   tag's commit, path prefixes remapped, `cargo-auditable` on.
4. **Rebuild and compare.** A second job on a fresh runner builds the node binaries again from the same commit, and
   the workflow stops unless the digests match. A reproducible build lets a reviewer check a binary against the
   source, not only against the workflow.
5. **Assemble** the artefacts below, the CycloneDX bill of materials (Rust crates and the npm tree) and the
   manifest.
6. **Sign** the manifest keylessly and attest build provenance (SLSA) for every artefact, both as Sigstore bundles in
   the public transparency log.
7. **Verify before publishing** with the same verifier the updater uses. A release the node would refuse is never
   published.
8. **Publish** an immutable GitHub release, whose assets and tag are locked once published and which GitHub attests.
   Then the index workflow adds the version.

### What a release contains

This table replaces the one in the lifecycle note, "What a release contains".

| Artefact | Per | For |
| --- | --- | --- |
| Debian package `kelva_<version>_<arch>.deb` | x86\_64, arm64 | First install and package changes: the updater, its units, the Sigstore trust material, the seed build, the `kelva` tool |
| Update file `kelva-<version>-<arch>.kup` | x86\_64, arm64 | Every update, downloaded or carried in: one tar with the manifest, its bundle, that architecture's build and the Sigstore TUF snapshot |
| Plain archive | x86\_64, arm64 | Other distributions, appliance builders |
| Laptop tool archive | macOS arm64, Windows x86\_64, Linux x86\_64 and arm64 | The `kelva` tool alone, for `kelva release`, `kelva update` from afar and `kelva authority` |
| Container image | x86\_64, arm64 | The bench and evaluation only (decided) |
| `manifest.json`, `manifest.sigstore.json` | Version | The one signed object |
| Bill of materials, provenance bundles, release notes | Version | Reviewers; listed with their hashes in the manifest |

### The manifest

One JSON object, revision 1, at most 64 KiB, parsed strictly and with unknown fields refused.

| Field | Meaning |
| --- | --- |
| `version` | Equal to the tag without its `v`, and to the version in the signing certificate's tag |
| `channel` | `stable` or `candidate` |
| `commit` | The source commit; must equal the certificate's source digest |
| `min_updater` | The lowest updater version that may install it (decided) |
| `store_layout`, `converts_from` | The store layout this build writes, and the oldest version whose store it converts |
| `engine`, `library`, `bacnet` | The pinned engine commit and version, library commit and rusty-bacnet commit, so a person sees a requalification coming before preflight |
| `security` | Advisory ids this release fixes; empty when none. Drives automatic apply |
| `files[]` | Name, kind, architecture, size, SHA-256, executable flag |

### What the verifier requires

On top of the certificate chain, the inclusion proof and the file hashes the lifecycle note names:

- Issuer `https://token.actions.githubusercontent.com`, and identity exactly
  `https://github.com/jscott3201/kelva/.github/workflows/release.yml@refs/tags/v<version>` with `<version>` the
  manifest's version, so a signature made for one version cannot pass as another.
- Certificate extensions: source repository the Kelva repository, source digest equal to `commit`, trigger a tag
  push, runner environment `github-hosted`, so a self-hosted runner cannot sign a release.
- One verifier, a module of `kelva-base` behind the feature `release-verify` (because `kelva-cli` may depend on
  `kelva-base` only), used by the updater, the node's early check and the laptop tool. A file the laptop called good
  is checked by identical code on the box. It has no network client and no certificate store. It is built on the
  Sigstore project's `sigstore-verify` and `sigstore-trust-root` crates (BSD-3-Clause), verify-only. The lifecycle
  note named the older `sigstore` crate and left offline verification untried; AIO-273 tries it first, on a bundle
  logged in a Rekor v2 shard.

## Channels and the release index

A site follows one channel (decided 2026-12-20, owner question 2):

| Channel | What lands there | Who should follow it |
| --- | --- | --- |
| `stable`, the default | Every `vX.Y.Z` release; security fixes as patch releases | Every building |
| `candidate` | `vX.Y.Z-rc.N`, at least 14 days before each minor release | The pilot site and bench boxes that try a release early |

There is no nightly channel: untested builds do not belong on a box that commands equipment. Long-term support is
decided at 1.0. A candidate sorts before its release, so a node on `candidate` moves from `0.13.0-rc.2` to `0.13.0`
as an ordinary newer version. A node on `stable` never offers a candidate; a person may still carry one in as a file
and is warned.

**The index** is `index.json`, revision 1, at most 256 KiB, at a fixed address on the repository's GitHub Pages,
signed by its own workflow, `release-index.yml`:

- It lists each release with its version, channel, date, manifest digest, security flag, `converts_from`,
  `min_updater`, size per architecture and the address of each update file and package.
- It carries `issued` and `expires`, 14 days later. The workflow re-signs it every 7 days and after each release.
- The workflow runs from `main` only, in an environment of its own with no approval so the weekly re-sign needs no
  person, and verifies every listed manifest bundle before it signs. Its identity, `release-index.yml` on
  `refs/heads/main`, is checked exactly.

A stolen index job can withhold a release, freeze the list until it expires or mislabel a channel. It cannot add a
build: the updater still checks each manifest against the release workflow. A node refuses an index older than one
it has already seen. Past `expires`, or with the node's clock untrusted, the list is shown as out of date with its
age, and a person may still install a release whose manifest verifies.

## Skipping versions

Decided 2026-12-20 (owner question 4): until 1.0 every build carries every store conversion since v0.12 and runs
them in order, so any newer build converts any older store in one switch, and `converts_from` stays `0.12.0`. Each
release still adds one forward conversion from the release before, tested against that release's fixture site. At
1.0 the project sets a floor, and the index then names the stepping-stone versions a site below it passes through.
The preflight runs the whole chain on a copy, so a broken chain shows before the node stops. This amends
[`configuration-identity.md`](configuration-identity.md), "Updates go release by release".

## Keeping Sigstore's trusted root current

Rekor v2, Sigstore's transparency log since October 2025, rotates into a new shard periodically, roughly yearly, and
distributes each new log key through Sigstore's TUF repository. Builds reach a node through the updater while the
package changes rarely, so a trusted root shipped only in the package would stop every node verifying new releases
at each rotation.

Decided 2026-12-20 (owner question 1): the package ships Sigstore's TUF `root.json` beside `trusted_root.json`. Each
update file carries a snapshot of Sigstore's TUF metadata: the newer `root.json` versions, the targets metadata and
the `trusted_root.json` it names. At the stage act the updater walks that chain offline, each root signed by the
threshold of keys of the one before, from its own newest known root, and keeps the newer trusted root and root in
its own directory when the chain holds. It ignores TUF's expiry times, because freshness here comes from newest-wins
and the index, not from TUF. A chain that does not hold leaves the current root in place, and the node says "trusted
root out of date" and names the package to install, as the lifecycle note already says. This removes the manual
step after each log rotation from AIO-273's acceptance; Sigstore's root keys change far less often than its log.

## First install

The version is chosen before anything reaches the box.

1. **Get the laptop tool** from the GitHub release page. A tool cannot vouch for itself, so its first check is done
   with something else: GitHub's `gh release verify-asset` against the immutable release, or `cosign verify-blob`
   on its bundle. The install guide shows both. From then on the tool checks its own next version
   (`kelva release fetch --laptop`), which matters because the same binary holds the site authority's keys.
2. **Choose.** `kelva release list` shows the channel's releases from the signed index. On a terminal,
   `kelva release` opens a picker screen; `kelva release list --json` is its plain twin.
3. **Fetch and prove.** `kelva release fetch <version> --arch <arch>` downloads the package and the update file,
   verifies them, and writes them with a short proof: repository, workflow, tag, commit and log time. A file that
   fails is deleted, never left half-written.
4. **Install.** Copy to the box and `apt install ./kelva_<version>_<arch>.deb`. The package asks the updater to
   install its seed build, which the updater verifies again before anything runs.
5. **`kelva setup`** at the box: interface roles, **Version**, certificates (`certificate-tooling.md`),
   then the address, setup code, fingerprint and QR code.

A box with internet can run `kelva release fetch` itself, as an ordinary user, with the same checks.

**Which versions are offered** (decided 2026-12-20, owner question 3): the newest release of the channel is the
default and is marked "supported". Any other version may be named, to match a site's other nodes or a library
qualification, and is marked "not supported" before 1.0, with the reason. The no-older rule applies from the first
installed build on.

**The Version step** shows only when the box can reach the index and a newer release of the site's channel than the
seed exists; otherwise it says which version is installed and moves on. It asks once, "check for a newer release
now?", which does not turn on the daily update check: that stays the setup page's question, off by default. If the
person takes the newer release, the node fetches its update file and the updater stages, preflights and switches in
the ordinary way. It is the one terminal screen that may start a switch, and only while the store holds no published
configuration, so no equipment is bound and no claim exists.

**Appliance images** for the reference hardware (AIO-21) are built from a release package and carry its seed; the
Version step does the rest on site.

## Updating later

| Stage | What a person sees | Updater act |
| --- | --- | --- |
| Find | The channel's releases newer than the running one, from the index or an uploaded update file; security fixes first; engine or library changes marked "requalifies sequences" | none |
| Get | Download progress, or the upload | none |
| Verify | Signer, tag, commit, log time, bill of materials, release notes; a refusal with its typed reason | `stage` |
| Preflight | Per deployment: same, changed or cannot load; the store conversion; the settings check; the expected stopped time | `preflight` |
| Apply | Now or at the next update window; fresh sign-in; what keeps running meanwhile | `switch` |
| Watch | The 15-minute health window as a checklist that fills: store open, API answering, each network back, each deployment back, clock trusted; then committed or returned | window |

After a commit, **Go back** (the updater's `rollback`) is offered, local only, until the next update is staged.

**The web workspace** has one page, Node, Updates, for Administrators: the running build and channel at the top, the
waiting release as a stepper, and the history of updates, returns and rollbacks with their audit records. It shows
the package too: the updater's version, the date of the trust material, and "package upgrade needed" with the steps
when a manifest asks for a newer updater. The header carries a quiet badge while a release waits and a High one after
a return. A phone shows the status and the waiting notice read-only.

**The `kelva` tool:**

| Command | Where | Does |
| --- | --- | --- |
| `kelva update status` | Box or remote | Running build, channel, waiting release, window state, last updater result |
| `kelva update check` | Box or remote | One check against the index now; asks for consent when the daily check is off |
| `kelva update get <version>`, `upload <file>` | Box or remote | Fetch or send an update file to the node |
| `kelva update preflight <version>` | Box or remote | Stage and preflight; prints the per-deployment result |
| `kelva update apply <version> [--at-window]` | Box or remote | Switch now or at the next window; refused without a fresh preflight |
| `kelva update cancel`, `rollback` | Box; rollback local only | The updater acts of the same names |
| `kelva release list`, `fetch`, `verify`, `notes` | Laptop or box | The index, downloads and proofs, with no node involved |

Every command takes `--json` and returns the API's document. On a terminal `apply` asks the person to type the
version unless `--yes` is given, which a script or agent must pass on purpose.

**The console** (`kelva console`) gains an Updates pane beside the Certificates pane: the six stages and the window
checklist, read only. It is what a person at the box needs when the web workspace is the thing that broke.

### Policy settings

Four settings in the Platform group of node settings ([`settings-and-rights.md`](settings-and-rights.md)),
Administrator, every change audited:

| Setting | Values | Default |
| --- | --- | --- |
| Channel | stable, candidate | stable |
| Daily update check | off, on | off (decided) |
| Get automatically | off; download and verify; download, verify and preflight | off |
| Apply automatically in the update window | never; security patch releases of the running minor version | never |

Decided 2026-12-20 (owner question 5): automatic apply goes no further than a patch release of the running minor
version whose manifest lists a security advisory, inside the update window, with the decided conditions (an
all-same preflight, no demand response event, no tripped stop switch, no Emergency claim). A minor or major release
always waits for a person, because the engine or library inside it can change sequence behaviour.

## The package

Decided 2026-12-20 (owner question 6): in the first release the Debian package is downloaded from the GitHub release
and proven with the laptop tool; there is no apt repository. Builds update through the updater; the package itself
changes only when the updater, its units or the trust material do. When a manifest asks for a newer updater, the
updater refuses with "upgrade the package" (decided) and the Updates page and `kelva update status` give the exact
`kelva release fetch --package` and `apt install` steps. An apt repository would need a long-lived signing key for
its package index; it may follow after the first release, signing only that index, never a build.

## Shared with the certificate tooling

Agreed with the certificate tooling pass on 2026-12-20. There is one `kelva` binary, also built for laptops; this
note owns `kelva release` and `kelva update`, and `certificate-tooling.md` owns
`kelva authority`. `kelva setup` has the Version step before the certificates step; `kelva console` has the Updates
and Certificates panes side by side. The terminal rules are unchanged. The updater never holds a TLS key or reads a
certificate, and the release verifier has no certificate store.

## Threats and tests

Each row is a case for the threat model's S11 row and AIO-273.

| Case | What happens |
| --- | --- |
| A valid signature for one version presented as another | Refused: the certificate's tag must equal the manifest's version |
| A build from a self-hosted runner, another branch or another workflow | Refused by the runner, ref and workflow checks |
| A manifest commit that differs from the certificate's source digest | Refused |
| The two builds of the rebuild job differ | Nothing is signed or published |
| A stolen index job | Withholds or freezes the list until it expires; cannot add a build |
| An older index from a mirror or proxy | Refused when a newer one was seen; past expiry shown as out of date |
| A compromised laptop | Can only hand over a file, which the updater checks again with its own trust material |
| A truncated, oversized or linked update file | Refused by the updater's bounded unpacking (decided) |
| A Sigstore log rotation | The update file's TUF snapshot carries the new trusted root; a broken chain names the package to install |
| A TUF snapshot with a forged or out-of-order root | Refused; the current trusted root stays |
| Sigstore down on release day | The release waits; no site changes |
| An untrusted node clock | Signatures are checked against the log's and timestamp authority's times; only the index's freshness is shown as unknown |
| A site several versions behind | One switch converts through the chain; a broken chain shows in preflight, before the stop |
| A candidate carried onto a stable site | Installed with a warning; the site moves on at the next stable release |
| Automatic apply of a minor release, or of a patch without an advisory | Never: waits for a person |

## Build issues

All in v0.12 First release. AIO-273 is amended with the workflow, manifest, identity check, rebuild job,
provenance, immutable release, laptop archive and TUF snapshot, and loses the manual root step from its acceptance.
New issues: the release verifier module; the signed release index and the node's check of it; `kelva release` on the
laptop with its picker; the Updates page, the `kelva update` commands and the policy settings. AIO-390 gains the
Version step, AIO-391 the Updates pane, AIO-263 the packaged TUF root, and AIO-590 the tag ruleset.

## Options rejected

| Option | Why not |
| --- | --- |
| A long-lived signing key (GPG, minisign) | Contradicts the keyless decision |
| A TUF repository for Kelva's own releases | Needs Kelva root keys held offline; the signed index and newest-wins cover freeze and replay |
| Self-hosted runners for releases | A runner the project keeps is a place to plant a build |
| One signature per file | One manifest keeps one check and lets the updater refuse unlisted files |
| An index without expiry | A frozen mirror could hide a security release indefinitely |
| A nightly channel | Untested builds on a box that commands equipment |
| A `curl … \| sh` installer | Runs unverified code as root before any check |
| Version choice on the web setup page | It opens only after roles are set, when the seed already runs; the terminal step is earlier and works headless |
| Update acts on terminal screens after setup | A surface that can start a switch with weaker review than a fresh sign-in |
| Automatic apply of minor releases | Engine and library changes requalify sequences; a person reads that preflight |
| Updating the package through the updater | The package manager owns the package, so a broken updater stays fixable (decided) |
| An apt repository in the first release | A long-lived key for a package that rarely changes (question 6) |

## Owner questions

| # | Question | Answer |
| --- | --- | --- |
| 1 | How does a node keep Sigstore's trusted root current? | The update file carries Sigstore's TUF metadata; the updater walks the root chain offline. Owner, 2026-12-20, as recommended |
| 2 | Which channels before 1.0? | `stable` (default) and `candidate`; no nightly; long-term support at 1.0. Owner, 2026-12-20, as recommended |
| 3 | Which versions may a first install pick? | Newest of the channel by default; any named version, marked "not supported" before 1.0. Owner, 2026-12-20, as recommended |
| 4 | How does a site skip versions? | Every build carries every conversion since v0.12 until 1.0; a floor at 1.0. Owner, 2026-12-20, as recommended |
| 5 | How far may automatic updates go? | Off by default; at most security patch releases of the running minor version in the window. Owner, 2026-12-20, as recommended |
| 6 | How does the package reach sites? | From the GitHub release only in the first release; an apt repository later. Owner, 2026-12-20, as recommended |

## Sources, and what was not checked

- [Rekor v2 GA](https://blog.sigstore.dev/rekor-v2-ga/), Sigstore blog, 2025-10-10: periodic shard rotation, log
  keys through TUF, a separate timestamp service. Read 2026-12-20.
- [sigstore-rust](https://github.com/sigstore/sigstore-rust): `sigstore-verify`, `sigstore-trust-root`,
  `sigstore-tuf`, version 0.18.0 on crates.io (2026-12-03). Read 2026-12-20.
- GitHub documentation on [immutable releases](https://docs.github.com/en/enterprise-cloud@latest/code-security/concepts/supply-chain-security/immutable-releases)
  and [verifying release integrity](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity).
  Read 2026-12-20.
- Not checked: the format of GitHub's release attestation; that `sigstore-verify` verifies a Rekor v2 bundle fully
  offline; how often Sigstore's TUF root itself has rotated. AIO-273 checks the second first.
