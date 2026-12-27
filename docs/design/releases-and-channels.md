# Kelva design note: releases, channels and choosing a version

Status: accepted by the owner on 2026-12-20, all seven owner questions answered, six as recommended and the seventh through the build lead (AIO-788). Fix rounds 1
and 2 after the build lead's reviews the same day. Design only: nothing here is built. It builds on
[`node-lifecycle-security.md`](node-lifecycle-security.md) ("Signed updates and the update path"),
[`node-updater.md`](node-updater.md) and [`assistant-process.md`](assistant-process.md) and reopens none of them:
releases stay signed keylessly with Sigstore, the node updater does the check that counts, no older build ever
installs, and the assistant arrives as its own release file beside the node's. Where this note and those differ on
the release workflow, the manifests, the index, channels or the update screens, this note wins; on the updater's
acts, the updater note wins. The certificate tooling that shares the `kelva` tool with it is in
[`certificate-tooling.md`](certificate-tooling.md).

Amended on 2026-12-23 (owner): the repository is named `kelva-bms`, so the signing identity, the release origin and the
Pages address carry that name.

Amended on 2026-12-21 (owner, AIO-969): every published advisory also exists as a file a tool can read, and the release
file carries those of this release and earlier ones ("Security advisories a tool can read"). Its sizes and its place in the file are
design-lead calls.

## Summary

A person picks a version on a laptop, the `kelva` tool proves it with the same code the box will use, and the box
installs a Debian package that is already proven. Later updates follow one flow of six stages, **Find, Get, Verify,
Preflight, Apply, Watch**, on the web workspace, the `kelva` tool and the console screen, over the accepted updater.

- **One release workflow** on GitHub-hosted runners builds every artefact from one tag, rebuilds the node and
  assistant binaries on a fresh runner and stops unless they match, signs one manifest per product (node and
  assistant), attests provenance and publishes an immutable GitHub release. The identity check binds the signing
  certificate's ref to the manifest's version and the repository by its numeric identifiers, not only its name.
- **Two channels before 1.0**, `stable` and `candidate`, read from the signed manifest. A signed index lists what
  exists; its `issued` time is bounded by the signature's timestamp, so a stolen index job cannot freeze nodes for
  good.
- **Sigstore's trusted root stays current without a visit:** each release file carries Sigstore's TUF metadata, and
  the updater walks it offline by the TUF client rules, with version floors in place of expiry.
- **A site far behind catches up in one switch:** from v0.12 until 1.0 every build carries every store conversion since the
  layout of v0.5.2, and a layout is frozen across a minor version's candidates, release and patches.
- **Automatic updates are off by default** and go at most as far as security patch releases of the running minor
  version on the node's own channel, in the update window, on an all-same preflight.
- **The package comes from the GitHub release only** in the first release; an apt repository may follow.

## Decisions this note respects

| Decision | What it means here |
| --- | --- |
| Releases signed keylessly in CI with Sigstore, checked offline against a packaged root; no long-lived signing key (lifecycle note, question 4) | A manifest per product is the signed object. No repository key, no GPG |
| No older version installs; newest-wins replaces TUF's replay protection for Kelva's own releases | Applies from the first installed build on. A first install may pick any version (question 3 below) |
| The updater: package-owned, no network, fixed request grammar; stage, stage-assistant, preflight, switch, window, return, rollback ([`node-updater.md`](node-updater.md)) | Unchanged. Both stage acts also walk the Sigstore TUF snapshot (below) |
| The assistant: its own release file per version with its own manifest and the same identity, fetched only on a box with the assistant marker; a node update never waits on it ([`assistant-process.md`](assistant-process.md)) | Every artefact, index entry, download and stage below has an assistant twin; the manifest names its product |
| Update check off by default, no identifier, signed metadata only, at most daily; nothing sent until a person says yes (lifecycle note, question 8) | The check reads the signed index; the setup Version step asks before it contacts anything |
| Unattended updates need an update window and an all-same preflight, never during a demand response event, a tripped stop switch, an Emergency claim or a reachability change that waits for its confirmation | Automatic apply adds a version and channel rule on top (question 5) |
| Stage and apply are the Administrator's "Restore and update" right with a fresh sign-in; remote needs an owner administrator with a fresh second factor; restore and rollback are local only; agents never hold "Restore and update" ([`settings-and-rights.md`](settings-and-rights.md)) | Unchanged on every surface. Turning automatic apply on from afar needs the same as a remote apply |
| Terminal screens: no equipment writes, a plain twin for every screen ([`terminal-screens.md`](terminal-screens.md)) | Update acts stay off screens too, with one exception before any site data exists (rule 1 amended) |
| Only the latest release is supported until 1.0, and v0.5.2 until v0.12 | Older versions are marked "not supported" wherever they are offered |
| One forward conversion per new layout from the first candidate of `v0.12` ([`configuration-identity.md`](configuration-identity.md), question 7) | Conversions are keyed by the layout number ([data-and-service-patterns.md](data-and-service-patterns.md)), which changes only at a minor version; until 1.0 each build keeps them all (question 4) |

## The release workflow

`release.yml`, started by a release tag, does these steps in order. It signs in its own job steps, never through a
reusable workflow, because a reusable workflow would put that workflow's ref in the certificate instead.

1. **Tag.** The lead creates the `v*` tag (owner, 2026-12-26), by the steps of [`release.md`](../release.md). One tag
   ruleset lets only a repository administrator create such a tag, and another forbids moving or deleting one (AIO-590).
   Immutable releases are switched on for the repository.
2. **Approve.** The job waits in the protected environment `release` for the owner's approval (decided). Nothing
   else may use that environment. The owner gives it, also when the lead has created the tag: until then nothing is
   built, signed or published.
3. **Build** on GitHub-hosted runners only, x86\_64 and arm64 natively: `--locked`, the toolchain from
   `rust-toolchain.toml`, the web workspace from its lockfile with install scripts off, `SOURCE_DATE_EPOCH` from the
   tag's commit, path prefixes remapped, `cargo-auditable` on.
4. **Rebuild and compare.** A second job on a fresh runner builds the node, updater and assistant binaries again from
   the same commit, and the workflow stops unless the digests match. A reproducible build lets a reviewer check a
   binary against the source, not only against the workflow. This fails closed: while the builds differ, no release
   can publish, and the fix (an unpinned input, a timestamp, a path) is a release blocker like any other.
5. **Assemble** the artefacts below, the CycloneDX bill of materials (Rust crates and the npm tree) and the two
   manifests.
6. **Sign** each manifest keylessly, with an RFC 3161 timestamp from a timestamp authority in each bundle, and attest
   build provenance for every artefact, all as Sigstore bundles in the public transparency log. The project claims
   no SLSA level: provenance from GitHub's attestation action is Build level 2 unless an isolated reusable workflow
   is used, which the signing rule above rules out.
7. **Verify before publishing** with the same verifier the updater uses. A release the node would refuse is never
   published.
8. **Publish** an immutable GitHub release, whose assets and tag are locked once published and which GitHub attests.
   Then the index workflow adds the version.

### What a release contains

This table replaces the one in the lifecycle note, "What a release contains".

| Artefact | Per | For |
| --- | --- | --- |
| Debian package `kelva_<version>_<arch>.deb` | x86\_64, arm64 | First install and package changes: the updater, its units, the Sigstore trust material, the seed build, the `kelva` tool |
| Debian package `kelva-assistant_<version>_<arch>.deb` | x86\_64, arm64 | Opting a box in to the assistant: the marker, its user and its seed assistant release ([`assistant-process.md`](assistant-process.md)) |
| Node release file `kelva-<version>-<arch>.kup` | x86\_64, arm64 | Every node update, downloaded or carried in |
| Assistant release file `kelva-assistant-<version>-<arch>.kup` | x86\_64, arm64 | The assistant beside a node build, only on a box with the marker |
| Plain archive | x86\_64, arm64 | Other distributions, appliance builders |
| Laptop tool archive | macOS arm64, Windows x86\_64, Linux x86\_64 and arm64 | The `kelva` tool alone, for `kelva release`, `kelva update` from afar and `kelva authority` |
| Container image | x86\_64, arm64 | The bench and evaluation only (decided) |
| `manifest-node.json`, `manifest-assistant.json`, each with its `.sigstore.json` bundle | Version, covering every architecture | The signed objects, also inside each release file. The node manifest lists the node's builds, Debian package, plain archives, laptop tool archives and records; the assistant manifest lists the assistant's builds and its package |
| Bill of materials, provenance bundles, release notes | Version | Reviewers; listed by hash in the node manifest |

For a box with the assistant marker, two files are carried in side by side, the node's release file and the
assistant's (`kelva release fetch --with-assistant` writes both). There is no outer container to parse. The node
puts each at its inbox name, `release` and `assistant-release`.

### A release file's layout

A `.kup` is an uncompressed tar whose members have fixed names in a fixed order, each with a size bound. The reader
refuses any other name, a repeated name, any other order, any member type but a regular file, and a total over its
bound, before it parses anything:

| Order | Member | Bound |
| --- | --- | --- |
| 1 | `manifest.json` | 1 MiB |
| 2 | `manifest.sigstore.json` | 64 KiB |
| 3 | `sigstore-tuf/root-<n>.json` in rising `n`, then `sigstore-tuf/targets.json`, then `sigstore-tuf/trusted_root.json` | 64 root files of 64 KiB each; targets 256 KiB; trusted root 256 KiB |
| 4 | `advisories/<id>.json`, one file per advisory, in rising order of name; none when the release carries none. `<id>` is `ghsa-` and three groups of four characters, each a lower-case letter or a digit, joined by hyphens | 32 files of 256 KiB each |
| 5 | `build.tar`, the build itself, unpacked under the updater note's rules | The updater note's unpack bounds |

After the layout, the TUF snapshot is walked first ("Keeping Sigstore's trusted root current"): it proves itself by
TUF signatures and is bounded above. The manifest and its bundle are then verified against the trusted root that
walk leaves, so a release logged in a log shard the node has not seen yet still verifies. Only then are the
advisories, by hash, and the build read. Every manifest entry of kind `advisory` must be present exactly once,
and a file under `advisories/` that the manifest does not list is refused with the whole release file.
Every manifest entry of kind `build` for the box's architecture must be present exactly once inside
`build.tar`, and `build.tar` holds nothing else, so a tar cut at an entry boundary or holding a repeated name is
refused even though each present file's hash matches. A manifest that lists no build for the box's architecture is
refused.

### The manifest

One JSON object per product and version, covering every architecture, revision 1, at most 1 MiB, parsed strictly with
unknown fields refused. The same manifest sits in each architecture's release file.

| Field | Meaning |
| --- | --- |
| `product` | `node` or `assistant`. The updater refuses a manifest whose product does not match the inbox name it arrived under (`release` or `assistant-release`), so one product's file cannot stand in for the other's |
| `version` | Equal to the tag without its `v`, and to the version in the signing certificate's source ref |
| `channel` | `stable` or `candidate`; a `candidate` version has a pre-release suffix and a `stable` one never has |
| `commit` | The source commit; must equal the certificate's source digest |
| `min_updater` | The lowest updater version that may install it (decided) |
| `layout`, `converts_from_layout` | Node only: integers, the layout number this build writes and the oldest it converts ([data-and-service-patterns.md](data-and-service-patterns.md), “The layout number”) |
| `engine`, `library`, `bacnet` | Node only: the pinned engine commit and version, library commit and rusty-bacnet commit, so a person sees a requalification coming before preflight |
| `security` | Advisory ids this release fixes; empty when none. Drives automatic apply |
| `files[]` | Name, kind, architecture (`x86_64`, `arm64`, a laptop platform, or `any`), size, SHA-256, executable flag. Kinds: `build` (inside a release file's `build.tar`), `package` (a Debian package), `archive` (a plain or laptop tool archive), `record` (bill of materials, provenance bundle, release notes) and `advisory` (a CSAF file). Only `build` and `advisory` entries are looked for inside a release file; the rest are checked by hash where they are used: a package or archive by `kelva release fetch` and `verify`, a record by a reviewer. Release files are not listed, since each carries the manifest, and the container image is not listed, since it is for the bench only |

### Security advisories a tool can read

A security team that watches many products reads advisories with tools, and a site with no internet sees only an id.

- **One source, two forms.** Each advisory is one short text file in the repository: affected versions, fixed version,
  severity, what is wrong, what to do until then, credits. The release tooling writes both the readable text of the
  GitHub security advisory and a CSAF file from it, so the two cannot differ. The id is the GitHub advisory's id. The
  source is merged with the fix or after it, never before, because the fix itself is what makes it public. The release
  workflow stops when an id in the `security` field has no `advisory` entry.
- **Format.** CSAF 2.0 (ISO/IEC 20153:2025). CSAF 2.1 became a Committee Specification on 2026-11-09; AIO-969 checks
  which of the two the common tools read before it is built. A file that does not pass the format's schema and its
  mandatory tests is not published.
- **Where, and how a tool finds it.** At a stable public HTTPS address, open to anyone, one folder per year, each file
  named by its id in lower case and beside a SHA-512 file. One ROLIE feed lists them all, and a `provider-metadata.json`
  names the feed, with the role `csaf_provider`. A `CSAF` line in the project site's `security.txt` points to that
  file, and `SECURITY.md` names the address. These are requirements 1 to 8, 15 and 18 of CSAF 2.0, section 7.1 (16 and 17 are optional). The
  OpenPGP signatures of a trusted provider are left out: they need a long-lived key, which the release path avoids. An
  advisory written after its fix was released is published there at once and travels in the next release file.
- **In the release file.** A release carries its own advisories first, then those of the earlier releases, the newest
  ones, until there are 32; inside the file they stand in order of name. The `security` field still names only what
  this release fixes. The Updates page shows all of them: those of the `security` field under "Fixed in this release",
  the rest under "Earlier advisories", newest first. The node does not work out which ones affect the running version;
  the affected and fixed versions are shown as the advisory gives them, so a site several versions behind sees
  everything the update fixes with no connection.
- **Trust.** Nothing in an advisory is read before the manifest is verified, and each file must match its hash there. A
  file that is missing, over its bound, not listed or different from its hash means that somebody changed the release
  file, so the whole file is refused like any other mismatch. A file that matches but cannot be parsed changes nothing
  about the update: the page shows the id and says that the text could not be read. Automatic apply reads the
  `security` field only, never an advisory's own text.
- **Who parses it.** The updater, which runs as root, checks sizes and hashes and never parses an advisory. The node
  does, after its own verification, in the short-lived child process for uploaded files
  ([supervision-recovery.md](supervision-recovery.md), "Untrusted heavy work"), since the release file may have been
  carried in by hand. It reads these fields and nothing else, and keeps the result as text with the update's record:

| CSAF field | Shown as | Bound |
| --- | --- | --- |
| `document.tracking.id` | Id; must equal the file's name, case apart | 64 characters |
| `document.title` | Title | 256 characters |
| `document.aggregate_severity.text` | Severity | One of low, medium, high, critical; anything else is shown as unknown |
| `document.tracking.initial_release_date`, `current_release_date` | Dates, and the order | RFC 3339 |
| `document.notes[]` titled Summary, Affected versions, Fixed version and What to do | Those four parts | One note of each title, 4 KiB each; a title that comes twice makes the file unreadable. Other notes are ignored and do not count |
| `vulnerabilities[].cve` | CVE ids | 16 |

- **On the screen** an advisory is plain text. A field over its bound makes the file unreadable, as above; nothing is
  cut in the middle. Links are shown but not followed.

## What the verifier requires

On top of the certificate chain and the file hashes the lifecycle note names:

- **A timestamp.** Rekor v2 returns no signed entry timestamp and no integrated time, so every bundle must carry an
  RFC 3161 timestamp from a timestamp authority that the trusted root lists, and the short-lived signing certificate
  must have been valid at that time. The inclusion proof and checkpoint are required as before. A bundle without a
  timestamp is refused.
- **The identity.** Issuer `https://token.actions.githubusercontent.com`; identity exactly
  `https://github.com/jscott3201/kelva-bms/.github/workflows/release.yml@refs/tags/v<version>` with `<version>` the
  manifest's version. Certificate extensions: trigger `push`; source repository ref exactly `refs/tags/v<version>`
  (the trigger alone does not tell a tag from a branch); source digest equal to `commit`; runner environment
  `github-hosted`; and the **numeric** source repository identifier and source repository owner identifier equal to
  the Kelva repository's and its owner's, so a deleted or renamed account whose name someone else registers cannot
  sign a release a node accepts.
- **The cost of moving the repository.** The identity, names and numbers, is built into the updater. Moving or
  renaming the repository or its owner therefore needs a package upgrade at every site before the first release from
  the new home. Its one rename, to `kelva-bms` (owner, 2026-12-23), comes before any signed release, so no
  site is affected. From the first signed release on it stays where it is.
- **One verifier**, a module of `kelva-base` behind the feature `release-verify` (because `kelva-cli` may depend on
  `kelva-base` only), used by the updater, the node's early check and the laptop tool. A file the laptop called good
  is checked by identical code on the box. It has no network client and no certificate store. It is built on the
  Sigstore project's `sigstore-verify` and `sigstore-trust-root` crates (BSD-3-Clause), verify-only. The lifecycle
  note named the older `sigstore` crate and left offline verification untried; AIO-273 tries it first, on a bundle
  logged in a Rekor v2 shard with a timestamp authority's timestamp.

## Channels and the release index

A site follows one channel (decided 2026-12-20, owner question 2):

| Channel | What lands there | Who should follow it |
| --- | --- | --- |
| `stable`, the default | Every `vX.Y.Z` release; security fixes as patch releases | Everyone who does not try candidates. Until a real building has run a release, its notes say so |
| `candidate` | `vX.Y.Z-rc.N`, at least 14 days before each minor release (for `v0.12`, at least the 30 days of its run, [performance-budget.md](performance-budget.md)), and every stable release too | The bench, and sites that choose to try a release early |

There is no nightly channel: untested builds do not belong on a box that commands equipment. Long-term support is
decided at 1.0. Versions order by semantic versioning: a candidate sorts before its release, and candidate numbers
compare as numbers (`rc.10` after `rc.9`). A node on `candidate` moves from `0.13.0-rc.2` to `0.13.0` as an ordinary
newer version. A node moved from `candidate` to `stable` keeps its candidate build until a newer stable release
exists, because no older build installs.

**The channel is read from the verified manifest, never from the index.** A node on `stable` never offers a release
whose manifest says `candidate`; a person may still carry one in as a file and is warned.

**The index** is `index.json`, revision 1, at most 256 KiB, at a fixed address on the repository's GitHub Pages,
signed by its own workflow, `release-index.yml`, with a timestamp authority's timestamp in its bundle. The user
guide is on the same site, and a deployment replaces the whole site, so each of the two workflows has to carry the
other's files along (AIO-793):

- It lists each version with its date and, per product, the manifest digest and size, security flag and
  `min_updater`, and per architecture the release file's name and size. It carries no channel: Find sorts a version
  by its suffix (a pre-release suffix is `candidate`), and Verify refuses a manifest whose `channel` disagrees with
  its version's suffix. Download addresses are not taken from the index: the node and the tool
  build them from the version on the fixed release origin (`https://github.com/jscott3201/kelva-bms/releases/download/`),
  over HTTPS, and fetch the index from the fixed Pages origin the same way: the node through the egress guard (threat
  model F6), the tool through its own client, outside it.
- It carries `issued` and `expires`. The verifier requires `issued` to be within 10 minutes of the bundle's
  timestamp-authority time, `expires` to be at most 14 days after `issued`, and, on the node, `issued` to be no later
  than its trusted clock plus 10 minutes. The workflow re-signs every 7 days and after each release.
- The workflow runs from `main` only, in an environment of its own with no approval so the weekly re-sign needs no
  person, and verifies every listed manifest bundle before it signs. Its identity, `release-index.yml` on
  `refs/heads/main` with the same numeric repository checks, is verified exactly.

A stolen index job can withhold a release or hold the list back for at most 14 days past its last signature, and it
cannot add a build or change a channel: both come from the manifest. It cannot date an index into the future,
because `issued` is tied to an independent timestamp. A node refuses an index older than one it has already seen.
Past `expires`, or with the node's clock untrusted, the list is shown as out of date with its age, and a person may
still install a release whose manifest verifies. `kelva update index-reset`, at the console only, audited, forgets
the newest index the node has seen, for recovery after a bad index was published.

## Skipping versions and candidates

Decided 2026-12-20 (owner question 4): until 1.0 every build carries every store conversion since the first store
layout installed at a real site, and runs them in order, so any newer build converts any older store in one switch.
Since 2026-12-23 that first layout is the one of the first candidate of `v0.12` (design lead, AIO-1137), and since
2026-12-24 the one of v0.5.2 Install, whose sites `v0.12` takes over with everything they have (owner, AIO-1167).

Conversions are keyed by the **layout number** (the node store, the history SQLite file, the bundle and audit export envelopes, the site directory, canonical documents and device profiles; sealed history files are never converted), not version, and a layout number is frozen from the first candidate of a minor
version through its release and every patch of it. A change to the store's layout lands only in a new minor version,
whose first candidate carries the conversion from the previous layout. So a site that follows `candidate`
and has a store since `0.12.0-rc.N` converts like any other site: its layout is 0.12's, and
`converts_from_layout` names v0.5.2's layout, number 1, until 1.0. A release that keeps its minor version's layout converts
nothing; each new layout adds one forward conversion from the layout before, tested against that release's fixture
site. The owner chose this on 2026-12-20 after the build lead's review, and the repository's rule 10 and
[`configuration-identity.md`](configuration-identity.md) are reworded to match. A security fix that needs a layout
change ships as a minor version, so it never applies automatically.

At 1.0 the project sets a floor, and the index then names the stepping-stone versions a site below it passes
through. The preflight runs the whole chain on copies of the node store and the history SQLite file, so a broken chain shows before the node stops. The
conversions themselves are in [`configuration-identity.md`](configuration-identity.md), "When store conversions begin".

## Keeping Sigstore's trusted root current

Rekor v2, Sigstore's transparency log since October 2025, is rotated into a new shard about every six months, and
each new log key reaches clients through Sigstore's TUF repository, as do new certificate authority and timestamp
authority keys. Builds reach a node through the updater while the package changes rarely, so a trusted root shipped
only in the package would stop every node verifying new releases within months.

Decided 2026-12-20 (owner question 1): the package ships Sigstore's TUF `root.json` beside `trusted_root.json`. Each
release file carries a snapshot of Sigstore's TUF metadata: every root version from the one in the oldest package
still able to install that release (the package of its `min_updater`) up to the current one, the current targets
metadata and the `trusted_root.json` it names. At `stage` and `stage-assistant` the updater:

1. **Walks roots by the TUF client workflow** from its newest known root: each next root must be version N+1 and be
   signed by a threshold of the previous root's keys and a threshold of its own. Each verifier walks from its own
   root, so a package several root versions behind still reaches the current one.
2. **Checks targets** against the newest root's targets role (a threshold of its keys), and keeps the targets version
   it accepted. A targets version lower than the one kept is refused.
3. **Replaces the trusted root** only from a targets version higher than the kept one, and only when the
   `trusted_root.json` hash matches the targets entry.
4. **Ignores TUF's expiry times**, because the version floors above stop replay of older metadata (which could
   otherwise name a trusted root still trusting a retired key), and freshness of Kelva's releases comes from
   newest-wins and the index.
5. **Then verifies the manifest** and its bundle against the trusted root the walk leaves. A walk that succeeds is
   kept even when the release is then refused, because the snapshot proves itself and owes nothing to the
   manifest.

Bounds: at most 64 root versions of 64 KiB each, at most 32 keys and 32 signatures per role, targets 256 KiB,
trusted root 256 KiB. A snapshot that fails any step leaves the current trust material in place; the node then says
"trusted root out of date" and names the package to install.

**Where the node reads it.** The updater keeps the checked root, its version, the targets version and the trusted
root in `updater/` (root, 0700) and copies them, after each successful walk, to `updater-out/trust/` (root, 0644 in a
0755 directory), which the node reads with a size bound for its early check, the setup Version step and `kelva
release verify` on the box. The updater never reads them back from there.

## First install

The version is chosen before anything reaches the box.

1. **Get the laptop tool** from the GitHub release page. A tool cannot vouch for itself, so its first check is done
   with something else: `gh release verify-asset v<version> <archive>` against the immutable release, or
   `cosign verify-blob --bundle manifest-node.json.sigstore.json`
   `--certificate-identity https://github.com/jscott3201/kelva-bms/.github/workflows/release.yml@refs/tags/v<version>`
   `--certificate-oidc-issuer https://token.actions.githubusercontent.com manifest-node.json`, then the archive's
   hash against that manifest. Without the exact identity and issuer the check proves nothing, and the install guide
   says so. From then on the tool checks its own next version (`kelva release fetch --laptop`), which matters because
   the same binary holds the site authority's keys.
2. **Choose.** `kelva release list` shows the channel's releases from the signed index. On a terminal,
   `kelva release` opens a picker screen; `kelva release list --json` is its plain twin.
3. **Fetch and prove.** `kelva release fetch <version> --arch <arch> [--with-assistant]` downloads the package and
   the release file (and the assistant's), verifies them, and writes them with a short proof: repository, workflow,
   tag, commit and timestamp. A file that fails is deleted, never left half-written.
4. **Install.** Copy to the box and `apt install ./kelva_<version>_<arch>.deb`. The package asks the updater to
   install its seed build, which the updater verifies again before anything runs. A box that opts in to the
   assistant installs `kelva-assistant` too, and the node then asks for `stage-assistant` as that note says.
5. **`kelva setup`** at the box: the check of the box ([`terminal-screens.md`](terminal-screens.md)), interface roles, **Version**, certificates ([`certificate-tooling.md`](certificate-tooling.md)), then the
   address, setup code, fingerprint and QR code.

A box with internet can run `kelva release fetch` itself, as an ordinary user, with the same checks.

**Which versions are offered** (decided 2026-12-20, owner question 3): the newest release of the channel is the
default and is marked "supported". Any other version may be named, to match a site's other nodes or a library
qualification, and is marked "not supported" before 1.0, with the reason. The no-older rule applies from the first
installed build on.

**The Version step** first asks "check for a newer release now?". Nothing is contacted before the answer, as the
lifecycle note's question 8 requires. On no, or when the index cannot be reached, the step shows the installed
version and moves on. On yes it fetches the index once, without turning on the daily update check (that stays the
setup page's question, off by default), and offers a newer release of the site's channel if one exists. If the
person takes it, the node fetches its release file and the updater stages, preflights and switches in the ordinary
way. It is the one terminal screen that may start a switch, and only while the store holds no published
configuration, so no equipment is bound and no claim exists ([`terminal-screens.md`](terminal-screens.md), rule 1 as
amended).

**Appliance images** for the reference hardware (AIO-21) are built from a release package and carry its seed; the
Version step does the rest on site.

## Updating later

| Stage | What a person sees | Updater act |
| --- | --- | --- |
| Find | The channel's releases newer than the running one, from the index or an uploaded release file; security fixes first; engine or library changes marked "requalifies sequences"; on a box with the assistant marker, whether each version's assistant release is present | none |
| Get | Download progress for the node release file and, with the marker, the assistant's; or the upload | none |
| Verify | Signer, tag, commit, timestamp, bill of materials, release notes, for each product; a refusal with its typed reason | `stage` (both files when both are present) |
| Preflight | Per deployment: same, changed or cannot load; what each built-in role gains and loses; the store conversion; the settings check; the assistant's check mode; the expected stopped time | `preflight` |
| Apply | Now or at the next update window; fresh sign-in; what keeps running meanwhile. A missing or failed assistant build does not block (decided) | `switch` |
| Watch | The 15-minute health window as a checklist that fills: store open, API answering, each network back, each deployment back, clock trusted; then committed or returned | window |

After a commit, **Go back** (the updater's `rollback`) is offered, local only, until the next update is staged.
Installing the assistant release of the running version on a box that has just opted in is its own short flow: Get
and Verify, then `stage-assistant`.

**The web workspace** has one page, Node, Updates, for Administrators: the running build and channel at the top, the
waiting release as a stepper, and the history of updates, returns and rollbacks with their audit records. It shows
the package too: the updater's version, the date and TUF versions of the trust material, and "package upgrade
needed" with the steps when a manifest asks for a newer updater or the trust material is out of date. The header
carries a quiet badge while a release waits and a High one after a return. A phone shows the status and the waiting
notice read-only.

**The `kelva` tool:**

| Command | Where | Does |
| --- | --- | --- |
| `kelva update status` | Box or remote | Running build, channel, waiting release, window state, last updater result, trust material versions |
| `kelva update check` | Box or remote | One check against the index now; asks for consent when the daily check is off |
| `kelva update get <version>`, `upload <file>` | Box or remote | Fetch or send release files to the node |
| `kelva update preflight <version>` | Box or remote | Stage and preflight; prints the per-deployment result |
| `kelva update apply <version> [--at-window]` | Box or remote | Switch now or at the next window; refused without a fresh preflight |
| `kelva update cancel`, `rollback` | Box; rollback local only | The updater acts of the same names |
| `kelva update index-reset` | Console only | Forget the newest index seen; audited |
| `kelva release list`, `fetch`, `verify`, `notes` | Laptop or box | The index, downloads and proofs, with no node involved |

Every command takes `--json` and returns the API's document. On a terminal `apply` asks the person to type the
version unless `--yes` is given, which a script must pass on purpose.

**The console** (`kelva console`) gains an Updates pane beside the Certificates pane: the six stages and the window
checklist, read only. It is what a person at the box needs when the web workspace is the thing that broke.

### Policy settings

These are box settings in the Platform group of the settings register ([`settings-and-rights.md`](settings-and-rights.md)),
Administrator, every change audited. They are per node, kept in the store, and never in the site directory, the
site export or a settings profile, so a profile cannot carry `candidate` onto a stable site (AIO-842). Where the
Remote update apply setting of [remote-administration.md](remote-administration.md) is "local only", a remote
change to channel, get automatically or apply automatically is refused too, with
`setting_remote_update_not_allowed`, since those decide what the node will apply. Moving back to stable, or turning either automatic setting off, only narrows what the node applies and is allowed remotely:

| Setting | Values | Default |
| --- | --- | --- |
| Channel | stable, candidate | stable |
| Daily update check | off, on | off (decided) |
| Get automatically | off; download and verify; download, verify and preflight | off |
| Apply automatically in the update window | never; security patch releases of the running minor version | never |
| Update window | A daily start time in the site time zone and a length of 30 minutes to 6 hours | 02:00, 2 hours |

Decided 2026-12-20 (owner question 5): automatic apply goes no further than a release whose **verified manifest**
lists a security advisory, is a patch of the running minor version, and has `channel` `stable`, or `candidate` on a
node that follows `candidate`. A candidate node takes stable security patches automatically too, because every
stable release lands on its channel. It runs inside the update window with the decided conditions
(an all-same preflight, no demand response event, no tripped stop switch, no Emergency claim, no reachability change
that waits for its confirmation). A minor or major
release always waits for a person, because the engine or library inside it can change sequence behaviour. Turning
automatic apply on, or changing the channel, from a remote session needs an owner administrator with a fresh second
factor, as a remote apply does, and as the site's remote update apply setting widens it
([`settings-and-rights.md`](settings-and-rights.md), cases 73 and 74).

## The package

Decided 2026-12-20 (owner question 6): in the first release the Debian package is downloaded from the GitHub release
and proven with the laptop tool; there is no apt repository. Builds update through the updater; the package itself
changes only when the updater, its units or the package-shipped trust material do. When a manifest asks for a newer
updater, the updater refuses with "upgrade the package" (decided) and the Updates page and `kelva update status`
give the exact `kelva release fetch --package` and `apt install` steps. An apt repository would need a long-lived
signing key for its package index; it may follow after the first release, signing only that index, never a build.

## Shared with the certificate tooling

Agreed with the certificate tooling pass on 2026-12-20. There is one `kelva` binary, also built for laptops; this
note owns `kelva release` and `kelva update`, and [`certificate-tooling.md`](certificate-tooling.md) owns `kelva authority`. `kelva setup` has
the Version step before the certificates step; `kelva console` has the Updates and Certificates panes side by side.
The terminal rules are unchanged except rule 1's one exception, the Version step. The updater never holds a key (no TLS key, not the data key, not the node signing pair, not the ACME account key,
not the site-link key) or reads a certificate, and the release verifier has no certificate store.

## Threats and tests

Each row is a case for the threat model's S11 row and AIO-273; the readers listed after the table join S2's fuzz
targets.

| Case | What happens |
| --- | --- |
| A valid signature for one version presented as another | Refused: the certificate's source ref must be `refs/tags/v<manifest version>` |
| A build from a self-hosted runner, another branch, another workflow or a reusable workflow | Refused by the runner, ref and workflow checks |
| A repository or owner name registered again by someone else | Refused: the numeric repository and owner identifiers differ |
| A bundle without a timestamp authority's timestamp, or a certificate not valid at that time | Refused |
| A manifest commit that differs from the certificate's source digest | Refused |
| A node manifest at `assistant-release`, or the reverse | Refused by the `product` check |
| A release file for another architecture | Refused: its manifest lists no build for the box's architecture that is present in `build.tar` |
| A manifest whose `channel` disagrees with its version's suffix | Refused |
| A release file cut at an entry boundary, with a repeated or unknown member, out of order, or over a bound | Refused before any parse of the build |
| The two builds of the rebuild job differ | Nothing is signed or published |
| A stolen index job dates an index into the future | Refused: `issued` must match the timestamp and the node's trusted clock |
| A stolen index job marks a candidate stable | No effect: the channel comes from the manifest |
| An older index from a mirror or proxy | Refused when a newer one was seen; past expiry shown as out of date |
| A compromised laptop | Can only hand over a file, which the updater checks again with its own trust material |
| A Sigstore log rotation | The release file's TUF snapshot carries the new trusted root, and it is walked before the manifest is checked, so the first release logged in the new shard verifies |
| A TUF snapshot with a skipped, forged or under-signed root, a lower targets version, or older targets naming an older trusted root | Refused; the current trust material stays |
| A TUF snapshot over a bound | Refused |
| Sigstore down on release day | The release waits; no site changes |
| An untrusted node clock | Signatures are checked against the timestamp authority's time; only the index's freshness is shown as unknown |
| A site several versions behind, or a site on a candidate | One switch converts through the layout chain; a broken chain shows in preflight, before the stop |
| A candidate carried onto a stable site | Installed with a warning; the site moves on at the next stable release |
| Automatic apply of a minor release, a patch without an advisory, or a candidate on a stable node | Never: waits for a person |
| The Version step before the person answers | Contacts nothing |
| An advisory file that is missing, over its bound, not listed in the manifest or different from its hash | The release file is refused |
| An advisory member whose name is outside the id's form | Refused by the layout reader, before the manifest is verified |
| A sample advisory | Its CSAF file passes the schema and the mandatory tests, and matches the readable text field by field |
| The updater is given a release file with an advisory that cannot be parsed | It never opens the text; the update goes on |
| An advisory that matches its hash and is not valid CSAF, or holds a field over its bound | The update goes on; the page shows the id and says that the text could not be read |
| An offline update from three versions back | The page shows the advisories of all three, with their text, and those of this release first |

New parsers for S2's fuzz targets: the release file reader (layout and bounds), the advisory reader, both manifests, the index, the TUF
root, targets and trusted root readers, and the trust material the node reads from `updater-out/trust/`.

## Build issues

All in v0.12 First release.

| Issue | What it builds |
| --- | --- |
| AIO-273 | The release workflow, both manifests, the identity and timestamp checks, the rebuild job, provenance, the immutable release, the laptop archive, the release file layout |
| AIO-792 | The release verifier module: manifests, bundles, the release file layout and bounds, the TUF walk with version floors |
| AIO-793 | The signed release index with its `issued` bounds and expiry, the node's check and the index reset |
| AIO-794 | `kelva release` on the laptop with its picker, including `--with-assistant` and `--laptop` |
| AIO-795 | The Updates page, the `kelva update` commands and the policy settings |
| AIO-390, AIO-391 | The Version step in `kelva setup`, asking first; the Updates pane in `kelva console` |
| AIO-263 | The packaged TUF root |
| AIO-969 | The advisory source and its two forms, the public address, the advisories in the release file and on the Updates page |
| AIO-590 | The tag ruleset for `v*` |
| AIO-546 | The `product` check against the inbox name; the TUF walk in `stage` and `stage-assistant`; `updater-out/trust/` |

## Options rejected

| Option | Why not |
| --- | --- |
| A long-lived signing key (GPG, minisign) | Contradicts the keyless decision |
| A TUF repository for Kelva's own releases | Needs Kelva root keys held offline; the signed index and newest-wins cover freeze and replay |
| Self-hosted runners, or signing through a reusable workflow | A runner the project keeps is a place to plant a build; a reusable workflow changes the identity |
| Trusting the repository by name only | A name can change hands; the numeric identifiers cannot |
| One signature per file | One manifest per product keeps one check and lets the updater refuse unlisted files |
| An index without expiry, or with an unbounded `issued` | A frozen or future-dated index could hide a security release indefinitely |
| Reading the channel from the index | A stolen index job could bring a candidate onto a stable node |
| Honouring TUF expiry offline | A node offline for weeks could never verify; version floors stop replay instead |
| A nightly channel | Untested builds on a box that commands equipment |
| Conversions between candidates | Undefined and untestable; the layout is frozen across a minor version instead |
| A `curl … \| sh` installer | Runs unverified code as root before any check |
| Version choice on the web setup page | It opens only after roles are set, when the seed already runs; the terminal step is earlier and works headless |
| Update acts on terminal screens after setup | A surface that can start a switch with weaker review than a fresh sign-in |
| Automatic apply of minor releases | Engine and library changes requalify sequences; a person reads that preflight |
| Updating the package through the updater | The package manager owns the package, so a broken updater stays fixable (decided) |
| An apt repository in the first release | A long-lived key for a package that rarely changes (question 6) |

## Owner questions

| # | Question | Answer |
| --- | --- | --- |
| 1 | How does a node keep Sigstore's trusted root current? | The release file carries Sigstore's TUF metadata; the updater walks the root chain offline. Owner, 2026-12-20, as recommended |
| 2 | Which channels before 1.0? | `stable` (default) and `candidate`; no nightly; long-term support at 1.0. Owner, 2026-12-20, as recommended |
| 3 | Which versions may a first install pick? | Newest of the channel by default; any named version, marked "not supported" before 1.0. Owner, 2026-12-20, as recommended |
| 4 | How does a site skip versions? | Every build carries every conversion since the first site layout until 1.0; a floor at 1.0. Owner, 2026-12-20, as recommended |
| 5 | How far may automatic updates go? | Off by default; at most security patch releases of the running minor version in the window. Owner, 2026-12-20, as recommended |
| 6 | How does the package reach sites? | From the GitHub release only in the first release; an apt repository later. Owner, 2026-12-20, as recommended |
| 7 | How do store layouts and conversions follow releases? (raised by the build lead's review) | The layout is frozen per minor version and changes only at a minor version's first candidate; patches and later candidates convert nothing; one forward conversion per layout change, tested against that release's fixture site; a security fix that needs a layout change ships as a minor version and needs a person to apply it. Rule 10 and `configuration-identity.md` question 7 are reworded to match. Owner, 2026-12-20, through the build lead |

The fix round's changes (the `issued` bounds, TUF version floors and the N+1 walk, the release file layout and
bounds, the assistant and the `product` field, the channel from the manifest,
asking before the Version step contacts the index, numeric repository identifiers, the root versions carried and
where the node reads them, the timestamp authority requirement) are design-lead corrections within those answers,
from the build lead's review of 2026-12-20. Freezing layouts per minor version went to the owner as question 7.

## Sources, and what was not checked

- [ISO/IEC 20153:2025](https://www.iso.org/standard/89986.html), CSAF 2.0, and the OASIS page of
  [CSAF 2.1](https://docs.oasis-open.org/csaf/csaf/v2.1/csaf-v2.1.html), Committee Specification 01 of 2026-11-09. Status
  read 2026-12-21. No CSAF file was written or checked, and no tool was tried.
- [Rekor v2 GA](https://blog.sigstore.dev/rekor-v2-ga/), Sigstore blog, 2025-10-10: periodic shard rotation, log
  keys through TUF, a separate timestamp service. Read 2026-12-20. The build lead checked Sigstore's Rekor v2 client
  notes the same day: no signed entry timestamp and no integrated time, so an RFC 3161 timestamp is required, and
  shards about every six months.
- [sigstore-rust](https://github.com/sigstore/sigstore-rust): `sigstore-verify`, `sigstore-trust-root`,
  `sigstore-tuf`, version 0.18.0 on crates.io (2026-12-03). Read 2026-12-20. Tried on 2026-12-23: with its
  default features `sigstore-tuf` brings `reqwest`, and with that a licence that `deny.toml` refuses. With
  `default-features = false` and `aws-lc-rs` the three build, pass `cargo deny` and bring no HTTP client, and the
  check of a root chain from bytes stays (`TrustedMetadataSet`). Targets are checked with `Metadata::verify_threshold`,
  because the set's own way wants a snapshot and an unexpired date, and the updater has neither. AIO-792 takes them that way.
- A download of a release asset from GitHub is answered with a redirect to another host (checked 2026-12-23), and the
  egress guard refuses redirects. The tool is outside the guard, and no note says yet whether its client follows one.
  AIO-1123 settles both before v0.12.
- GitHub documentation on [immutable releases](https://docs.github.com/en/enterprise-cloud@latest/code-security/concepts/supply-chain-security/immutable-releases)
  and [verifying release integrity](https://docs.github.com/en/code-security/how-tos/secure-your-supply-chain/secure-your-dependencies/verify-release-integrity).
  Read 2026-12-20.
- The TUF specification's client workflow: root N+1 signed by a threshold of the old and the new keys, and version
  rollback checks.
- Not checked: the format of GitHub's release attestation; that `sigstore-verify` verifies a Rekor v2 bundle with a
  timestamp fully offline; how many root versions Sigstore's TUF repository has today. AIO-273 checks the second
  first.
