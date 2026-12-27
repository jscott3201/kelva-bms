# Haxall as a Haystack test server for the bench

Exported on 2026-12-20 from the note accepted on 2026-12-19. This file is now the source: amend it by pull request. Its build issues are AIO-422 to AIO-425 (HX1 to HX4 below).

Accepted by the owner on 2026-12-19, with all three owner questions answered as recommended. Design only: nothing was built or run.

## Summary

Recommendation: use Haxall as the Haystack **interop target and conformance oracle** for the bench, in its own nightly, real-time lane. It should not be the per-PR Haystack device double, because it runs on wall time and cannot step in lockstep with the bench clock.

- **Licence.** AFL 3.0 is permissive with no source-sharing duty. Running it unmodified as a separate test server in CI puts no obligation on Kelva, and Kelva never links or ships it.
- **Runtime.** Pure JVM (Java 8 or later, Java 25 recommended), released as a ZIP every two to five months. A small image built in CI from the pinned release ZIP on a pinned Temurin base runs on x86-64 and 64-bit ARM. The repo’s own Dockerfile builds Fantom, Xeto and the Haystack defs from their `master` branches, so it is not reproducible and is not used.
- **Ops.** Haxall serves 14 of the 15 standard Haystack 4 ops; the one it does not serve is `invokeAction`. Watches have a 1-minute default lease, capped at 1 hour. `pointWrite` and `commit` need the admin role. Authentication is SCRAM SHA-256.
- **Seeding.** One bench site fixture generates a Zinc grid, posted through the `commit` op. Live values are driven by transient `curVal` and `curStatus` updates from the bench adapter, with Haxall’s demo mode off.
- **Findings already, from reading code only (H1 to H5).** Against Haxall, rusty-haystack’s `watch_sub` would be refused on a new watch (no `watchDis`). Its `lease` would be silently ignored (sent as a string, not a duration). It has no `refresh` poll, no typed read of the whole priority array, and its `formats()` call names a Haystack 3 op. These are the kind of defects the oracle exists to catch before a real site does.
- **What it cannot prove.** Haxall is the open core of one vendor’s server. Other BMS Haystack servers differ in auth (HTTP Basic), status mapping, ids, nav trees and limits, so real-BMS evidence comes only from captured exchanges of real sites, and v0.12 ships without it (owner, 2026-12-23, AIO-1137).

Nothing here was built or run when the note was written. On 2026-12-23 the client side of H1 to H4 was run with the published 0.10.1 against a local stub, and it sends what the table says; Haxall’s side is still from reading. Haxall was read at commit `a21237a` (2026-12-19, build 4.0.7 released 2026-10-23, 4.0.8 on `main`), and rusty-haystack at `bda6630` (0.10.1).

## What Haxall is

Haxall is SkyFoundry’s open source IoT data server, written in Fantom on the JVM. It is the open core of the vendor’s commercial server, and its releases follow that server’s builds. It holds a record database, histories, watches, priority-array points and protocol connectors. It serves the Haystack HTTP API at `/api/{project}/{op}`.

Why it matters for the bench: each op in Haxall’s server code carries the Haystack spec text and cites its chapter, and its build takes the Xeto and defs straight from Project Haystack’s own repositories. That makes it the nearest thing to a reference server that Kelva can run freely.

| Item | Value |
| --- | --- |
| Repository | [haxall/haxall](https://github.com/haxall/haxall) |
| Latest release | 4.0.7, 2026-10-23 (ZIP on GitHub releases) |
| Head read | `a21237a`, 2026-12-19; version 4.0.8 on `main` |
| Language and runtime | Fantom 1.0.82 on Java 8 or later, 64-bit |
| Licence | Academic Free License 3.0 |
| Release cadence | Every two to five months (public releases 4.0.3 to 4.0.7 were 10 to 22 weeks apart), following the vendor’s commercial server |
| Active authors in the last 50 commits | Two, both SkyFoundry |
| HTTP API versions | Version 4 (Haystack grids, the default) and version 5 (Xeto, selected by the `Xeto-Version` header) |

The 4.0.8 build converts stored user passwords and needs `hx migrate` on each database. The bench never keeps a database: it creates one fresh on every run (below), so no migration path exists to maintain.

## Licence and CI use

AFL 3.0 allows Haxall to run in Kelva’s CI with no change to Kelva’s `MIT OR Apache-2.0` licence. This reading comes from the licence text in Haxall’s `LICENSE` file. It is not legal advice.

| Clause | What it says | Effect on the bench |
| --- | --- | --- |
| 1 Copyright grant | Reproduce, modify and distribute, under any licence that does not contradict AFL | Running and packaging it is allowed |
| 3 Source code | The Licensor must provide source with each copy it distributes | A duty on SkyFoundry, not on Kelva |
| 4 Exclusions | No use of the licensor’s name or trademarks to promote derived products without permission | Kelva names Haxall only to say what the bench runs, never to promote |
| 5 External deployment | Making the work usable by others over a network counts as distribution | A CI container only Kelva’s jobs reach is internal use. A public bench service would be distribution, which AFL allows |
| 6 Attribution | Keep notices in the source of any derivative work, and mark it as modified | Kelva runs it unmodified, so nothing to mark. A bench image keeps Haxall’s `LICENSE` |
| 10 Termination for patent action | The licence ends for anyone who sues claiming that OSI-certified software under such a licence infringes a patent | No effect unless Kelva brings such a suit |

The FSF counts AFL 3.0 as incompatible with the GPL. That does not matter here: nothing GPL is combined with it, and Kelva only talks to it over HTTP.

Two more things have their own licences: the pinned JRE base image and any third-party jars inside the release ZIP. The bench image is never published, so they stay internal; a licence pass comes first if that ever changes. Replies recorded from Haxall are test data, kept only to replay in tests.

Rules for the bench:

- Haxall is a **test tool, never a dependency**. It is not in `Cargo.toml`, `deny.toml`, the node binary or the user guide’s install steps.
- Kelva **does not publish a Haxall image**. CI builds one from the pinned release ZIP. If the bench image is ever published, it carries Haxall’s `LICENSE` and says it is unmodified.
- The **seed data is Kelva’s own**, generated from the bench fixture. Project Haystack’s example sites (such as `alpha.zinc`) are not committed without first recording their licence.

## How it would run

Haxall needs only a 64-bit JVM, so one image serves x86-64 CI, ARM CI runners and an Apple silicon laptop natively. Unlike the BOPTEST worker, nothing in it is pinned to x86-64. ARM was not run: Haxall’s setup page shows a `macosx-aarch64` example, and Fantom is JVM bytecode with no native parts in the server path.

| Choice | Proposed | Why |
| --- | --- | --- |
| Source of Haxall | The release ZIP from GitHub releases, pinned by version and SHA-256 in `bench/haystack/HAXALL_PIN` | The repo’s Dockerfile builds Fantom, Xeto and the Haystack defs from `master`, so two builds can differ |
| Base image | `eclipse-temurin` JRE, pinned by digest; HX1 picks 21 or 25 and the digest names that one | A multi-architecture LTS JVM; Haxall asks for Java 8 or later and recommends 25 |
| Database | Created fresh per run with `hx init -headless`, then seeded; the superuser name and password reach `hx init` from the environment or a file only the job can read, never its command line, where the process list would show them | No state carried between runs; no `hx migrate` path to maintain |
| Credentials | Generated per run by the bench and passed by environment, never committed | Keeps secrets and UUID-shaped strings out of the tree |
| Network | Loopback or a job-local Docker network; port 8080 | Nothing outside the job reaches it |
| Where it runs | A `bench-haystack` part of the gate, nightly on x86-64 and ARM, and by hand | It is real time and needs Docker, which the per-PR gate avoids |
| Locally | The same image under Docker, or the ZIP with any JDK | Same commands on a developer laptop |

Not measured: start-up time, memory use and request latency. The job has a timeout and container memory and heap limits from its first run, set generously; HX1 records the numbers and tightens them. A red nightly is a finding to file, as with the Arm run, and does not block merges. HX1 also extends `scripts/check-pins.sh` to check `HAXALL_PIN`, and a ZIP whose SHA-256 differs from the pin fails the run closed, before anything starts.

Haxall’s `-noAuth` flag works only on loopback. The bench does not use it: every run signs in with SCRAM, as a real site would.

## Haystack ops, watches, history and sign-in

Haxall’s version 4 API covers what the Kelva Haystack driver needs: discovery, watches, priority-array reads and writes, and history reads. The one standard op it does not serve is `invokeAction`, which Kelva’s driver does not use. Read in `hxApi` (`PhApiFuncs`, `SysApiFuncs`, `ApiDispatchV4Ops`) and checked against the [Haystack Ops chapter](https://project-haystack.org/doc/docHaystack/Ops).

| Op | Served | Behaviour that matters to Kelva |
| --- | --- | --- |
| `about`, `ops`, `libs`, `defs`, `filetypes` | Yes | `filetypes` replaces Haystack 3’s `formats`, which Haxall does not serve |
| `read` | Yes | By filter (with `limit`) or by ids; unknown ids come back as rows of nulls |
| `nav` | Yes | A tree from `navId`; rows with an `id` map to records |
| `watchSub` | Yes | A new watch **requires `watchDis`** in the grid meta. `lease` must be a Number with a duration unit; default 1 min, capped at 1 h |
| `watchPoll` | Yes | Changes only, or every row with `refresh`; `curValSub` trims rows to `id`, `curVal`, `curStatus`. An unknown or expired watch returns an error grid |
| `watchUnsub` | Yes | Removes ids, or closes the watch with `close`; an unknown watch is not an error |
| `pointWrite` | Yes | Without `level` it returns the 17-level array with `val`, `who` per level. Writing **needs the admin role**; `who` is prefixed `Haystack.pointWrite`; level 8 takes a `duration` |
| `hisRead` | Yes | Single or batch; ranges `today`, `yesterday`, dates, date-times; results in the point’s time zone |
| `hisWrite` | Yes | Single or batch; refuses time zone, kind or unit conversion; tolerates duplicates and out-of-order samples |
| `close` | Yes | Ends the session |
| `invokeAction` | No | Not served by the daemon; its Haystack connector only calls it on other servers |
| `commit`, `eval` | Yes (non-standard, from the vendor’s commercial server) | `commit` adds, updates or removes records, and an update may be `transient`. Admin only. The bench uses these as its control channel, never the node |

Request-level failures come back as HTTP 200 with an error grid, which is the Haystack 4 contract. Pipeline failures use HTTP status codes. Replies default to Zinc; JSON (Hayson) is served for `application/json`.

**Watches and restarts.** Watches live in memory. A restarted container loses every watch, and the next poll returns an error grid. That is exactly the case Kelva’s driver must recover from by subscribing again.

**Sign-in.** Haxall offers SCRAM SHA-256 (the [Haystack auth](https://www.project-haystack.org/doc/docHaystack/Auth) mandatory scheme), with a handshake token, then a bearer token. It also has Basic, Hmac, Plaintext and OAuth2 schemes in its `auth` pod. Users have one of three roles: `op` (read only), `admin` and `su`. In the Haxall daemon an admin can edit users, so the only real boundary is op against admin. A disabled or expired user cannot sign in, and their open sessions close.

## Seeding a site model and driving values

The bench seeds Haxall from the same site fixture that drives its BACnet devices, so one building appears on both protocols with one set of names. Haxall’s own demo mode, which makes every unconnected point follow a sine wave, stays off (its default), because the bench must choose every value a test sees.

1. **Generate.** A generator in `bench/crates`, so bench containment and the gate cover it, turns the fixture (the gate plant’s air handler and five VAV boxes, first) into a Zinc grid: `site`, `equip` and `point` records with `siteRef`, `equipRef`, `kind`, `unit`, `tz`, `his` and `writable` tags, and fixed `id` values so goldens stay stable.
2. **Seed.** After `hx init`, the bench signs in as `su` and posts the grid to the `commit` op in `add` mode. Haxall’s own setup guide shows the same route with `ioReadZinc(...).commit`.
3. **Backfill history.** The bench posts a known series per historized point with `hisWrite`, covering a day boundary and a daylight-saving change. The node’s history pull must read it back exactly.
4. **Drive live values.** During a run, the bench adapter posts `commit` in `update` mode with `force` and `transient`, setting `curVal` and `curStatus`. The values come from the gate plant or a scenario script, on wall time.
5. **Writable points.** Points the node commands carry `writable` and `curTracksWrite`, so a `pointWrite` shows up in `curVal` and the node’s read-back has something to check. The bench writes some levels itself, as a second user, to play another writer.
6. **Sign-in accounts.** The seed adds an `op` user for read-only driver tests and an `admin` user for write tests, each with a generated password set through `passwordSet`.

The device double contract from the driver model maps onto Haxall and the bench’s fault logic like this:

| Device double ability | How the bench does it with Haxall |
| --- | --- |
| Answer | Haxall as seeded |
| Return a wrong type, or out of range | A transient `curVal` of the wrong kind, or past `minVal`/`maxVal` |
| Report each status | A transient `curStatus` set to each of the ten `CurStatus` values in Haystack’s `ph` library: `ok`, `stale`, `fault`, `down`, `disabled`, `unknown` and the four `remote` forms |
| Hold another writer’s value | A `pointWrite` at a higher level by the bench’s second user |
| Restart | Restart the container: watches and sessions are lost |
| Be replaced by another device at the same address | Swap in a database seeded with different ids behind the same URL |
| Move | Serve it on another port or host name |
| Go silent, answer slowly | The fault logic holds or delays responses |
| Refuse a subscription, report a full table | The fault logic answers `watchSub` with an error grid; Haxall itself sets no watch limit that was found |
| Apply a write, then time out | The fault logic forwards `pointWrite` and drops the reply |

The fault logic lives in `bench/crates` and is written once. In the per-PR lane it runs in process, behind the HTTP client that the node supplies, and reads the injected clock port, so holding or delaying a reply happens on the bench’s paused clock with no socket in between. That place waits for the first Haystack ask in [driver-binding.md](driver-binding.md). The client’s `Transport` trait of today is not enough: it takes whole grids, so a double behind it would skip the client’s sign-in, encoding and status handling, and test itself instead. In the nightly lane the same logic sits in a small HTTP forwarder in front of Haxall, on wall time.

## Fit with rusty-haystack’s client

The client’s op set lines up with Haxall’s, but reading both codebases side by side shows five places where the client would fail or quietly misbehave against Haxall (H1 to H5), and one path Haxall cannot test (H6). Since Haxall’s API code is shared with the vendor’s commercial server, the same gaps may show up at sites that run it; only such a site can show it. Nothing was run, so each row is a prediction for the first bench run to confirm.

| # | Client behaviour (rusty-haystack `bda6630`) | Haxall behaviour (`a21237a`) | Effect | Effect on the driver |
| --- | --- | --- | --- | --- |
| H1 | `watch_sub` sends only `lease` in the grid meta, never `watchDis` | A new watch reads `req.meta->watchDis`, which fails when the tag is missing; the spec says `watchDis` is required for a new watch | Opening a watch returns an error grid, so the driver cannot subscribe | Blocks |
| H2 | `lease` is sent as a string, for example `"1min"` | Reads `lease` as a Number with a duration unit; anything else is ignored | The lease silently stays at 1 min. A driver polling slower than that loses its watch every cycle | Degrades |
| H3 | `watch_poll` takes only the watch id: no `refresh`, no `curValSub` | Serves both | After a gap, the driver cannot ask for a full refresh, so a value that changed during the gap may never arrive | Degrades |
| H4 | `point_write` always sends a level; no `who`, no level-8 `duration`; reading the 17-level array needs a raw `call` | Without `level`, returns the array with `val` and `who` per level | The slotted write model’s “read every slot” step has no typed call. Asked of the stack’s design lead on 2026-12-23, with `who` and `duration` ([driver-binding.md](driver-binding.md)). It matters once Haystack writes are built, since AIO-193 is a read driver | Later |
| H5 | `formats()` calls the Haystack 3 op `formats` | Serves Haystack 4’s `filetypes`; `formats` is not found | An error if anything calls it | Cosmetic |
| H6 | Watch push over WebSocket | No Haystack WebSocket; Haxall is HTTP polling only | The WebSocket path cannot be tested here. The node’s driver should use HTTP watches, which matches the driver model’s “subscribe with a lease” mode | Note |

What fits without change, on reading: SCRAM SHA-256 with a handshake token and then a bearer token (the client folds parameter names to lower case, so Haxall’s `handshakeToken` is found); the `read`, `nav`, `defs`, `about` and `close` shapes; single `hisRead` and `hisWrite`; error grids returned as an error, not as data. That error (`ClientError::ServerError`) holds one fixed text and nothing of what the server said, so the driver cannot tell a lapsed watch from a refused request; more is asked of the stack ([driver-binding.md](driver-binding.md)).

The client leaves reconnect and resubscribe to the caller. Haxall’s in-memory watches make that testable: restart the container, and the driver in `kelva-drivers` must sign in again, open a new watch and catch up.

The client’s typed version 5 reads (`Xeto-Version: 5`) were written from Haxall’s source as contract evidence, with no server run, per rusty-haystack’s own docs. Haxall 4.0.7 serves version 5, so the bench is also the first live check of that path. Kelva’s driver does not need version 5 for its first release.

## Haxall as a conformance oracle for the driver kit

Haxall is the reference for what a Haystack server says on the wire, and the bench records it so per-PR tests can replay it. The driver kit then has two Haystack lanes that share one set of scenarios:

| Lane | Server | Clock | When | Proves |
| --- | --- | --- | --- | --- |
| Kit, per PR | A Rust Haystack double in `bench/crates`, answering from recorded Haxall exchanges, with the fault logic in process behind the HTTP client that the node supplies. It answers sign-in itself, with test credentials and the server half of SCRAM from `rusty-haystack-core`, because sign-in exchanges are redacted in the recordings | The bench’s paused clock, in lockstep | Every PR that touches the driver | The client’s sign-in, encoding and error handling, and the driver’s logic: silence rules, quality mapping, write model, recovery, on a repeatable trace |
| Oracle, nightly | Pinned Haxall in a container, behind the same fault logic as an HTTP forwarder (it reads each request so it can answer `watchSub` with an error grid or drop a `pointWrite` reply) | Wall time | Nightly on x86-64 and ARM, by hand, and on a Haxall or rusty-haystack pin advance | The driver works against a real server, and the double still matches that server |

How the oracle keeps the double honest:

1. **Record.** The nightly run captures each request and reply as Zinc. The recorder is part of the bench proxy, which sees raw SCRAM messages and bearer tokens, so it redacts by construction: the `Authorization` and `WWW-Authenticate` headers and every sign-in exchange are replaced before anything is written, and a test holds that no recording contains credential or token material. Recordings live beside the crate that replays them, so the lane input rules hold.
2. **Compare.** Before comparing, the recorder normalises the fields that change on every run: server time stamps, watch ids, session and handshake tokens. The comparison is on shape and on the values the bench seeded. A recording that still differs from the committed one fails the job. The diff is either a Haxall change (expected on a pin advance, then re-recorded under that issue) or a double that drifted (a bug).
3. **Replay.** The per-PR double answers from the committed recordings, so the kit tests Haxall-shaped replies without a JVM in the gate.

The Haystack scenarios, written once against the device double contract:

| Scenario | What passes |
| --- | --- |
| Sign in | SCRAM works; a wrong password, a disabled user and an expired session each give a typed error and a bounded retry, never a storm |
| Discover | Filter reads and a nav walk build the same planned points every run; ids are stable |
| Watch lifecycle | Subscribe, poll changes, full refresh after a gap, lease renewal, unsubscribe at stop |
| Server restart | Watches and the session are lost; points go stale under the silence rule, then the driver signs in, subscribes again and catches up |
| Status mapping | Each of the ten `CurStatus` values lands on one Kelva quality and flag set; compared byte for byte with a golden |
| Bad values | A wrong kind or an out-of-range value gives a bad-quality sample, not a panic or a dropped watch |
| Slotted write | Write at the claim’s level, read the whole array back, release only if the slot still holds the node’s value; another writer above stays untouched (once Haystack writes exist; AIO-193 is read only) |
| Read-only credential | A write with an `op` account is refused, reported once and never retried in a loop |
| History pull | A day boundary, a daylight-saving change, duplicates and a large range read in bounded memory, in the point’s time zone |
| Silence and slowness | The fault logic holds or delays replies; the declared silence rule fires on time |
| Write that times out | The fault logic applies a `pointWrite` and drops the reply; the driver does not send it again and reads to find the outcome (driver model scenario 7; once Haystack writes exist) |

Later, the oracle works the other way too. Haxall’s Haystack connector is a client, so it can sync from the node’s read-only Haystack server (AIO-156, after the first release) and show that a Haystack client from that vendor family reads Kelva’s output.

## What it can and cannot prove compared with a real BMS

Haxall proves that the Kelva driver speaks Haystack 4 the way its reference server does. It does not prove the driver copes with any particular vendor’s BMS, the field network behind that BMS, or a site’s scale.

| Question | Haxall on the bench | A real BMS at a site |
| --- | --- | --- |
| Wire format, op shapes, error grids | Proves it, against the reference shapes | Shows vendor deviations |
| SCRAM sign-in, sessions, roles | Proves SCRAM and the read-only versus write account split | Shows HTTP Basic (common on BMS Haystack add-ons), TLS with site certificates, and lockout policies |
| Watches, leases, restart recovery | Proves it, repeatably, with the fault logic | Shows real lease limits, watch caps and slow polls under load |
| Status mapping | Proves the ten standard `CurStatus` values | Shows how each vendor maps its own field statuses (for example BACnet reliability under the BMS) onto them |
| Priority-array writes | Proves the 17-level array, `who` and level 8 duration | Shows vendors that map levels to their own priority arrays or refuse some levels |
| History pull | Proves ranges, time zones, daylight saving, duplicates | Shows gaps, very long ranges, and vendor paging or limits |
| Ids, nav tree, tagging | Proves the driver handles a standard model | Shows vendor id forms, partial tagging and custom nav trees, which drive import and matching |
| Field behaviour behind the server | Nothing: values are what the bench commits | Shows real sensor behaviour, controller restarts and network loss |
| Scale and timing | Only the container’s own numbers | Shows thousands of points, real latency and a busy station |

Haxall is a test server, not a BMS stand-in: it runs on wall time and cannot sit on the bench segment beside the stand-ins, which share the bench clock. The recorded Haystack grid of the BMS stand-in (AIO-497, v0.12) serves a BMS’s own model for import tests; the replay double here (HX3, AIO-424) serves Haxall’s recorded replies for the driver kit. Where the two need the same Zinc reader they share it, but they are two pieces with two jobs.

So the evidence for the Haystack driver comes in three layers: the per-PR kit, the nightly Haxall oracle, and, once a site shares them, captured exchanges from its BMS. Those captures, redacted, become extra recordings for the per-PR double, so each vendor quirk found in the field stays tested afterwards.

## Proposed issues and owner questions

Four build issues and three owner questions follow from this note. The Haystack client driver is a v0.12 item (AIO-193), so the oracle lands in v0.11 to confirm H1 to H5 before that build starts.

| # | Issue | Milestone | Blocks |
| --- | --- | --- | --- |
| HX1 | Haxall oracle lane: image from the pinned release ZIP on a pinned Temurin JRE, `HAXALL_PIN`, a nightly `bench-haystack` gate part on x86-64 and ARM; record start-up time and memory | v0.11 | HX2, HX4 |
| HX2 | Haystack seed from the bench fixture (Zinc via `commit`), history backfill via `hisWrite`, and live values from the adapter via transient `commit`; `op` and `admin` accounts | v0.11 | HX4 |
| HX3 | Haystack fault logic (in process per PR, an HTTP forwarder nightly) and replay double in `bench/crates`, with the recorder and compare step for the nightly run | v0.11 | HX4 |
| HX4 | Haystack scenarios in the driver conformance kit (the table above) and the `CurStatus` mapping golden | v0.12 | AIO-193 acceptance |

Also: a comment on AIO-60 carrying H1 to H5 for rusty-haystack, and an amendment to the accepted bench note adding the Haystack lane, made in [simulation-bench.md](simulation-bench.md) when this note landed.

| # | Question | Recommendation | Answer |
| --- | --- | --- | --- |
| 1 | How is Haxall used in the bench? | A nightly oracle with a Rust replay double per PR, as above | Decided 2026-12-19, as recommended |
| 2 | When do the rusty-haystack findings go upstream? | Now, on AIO-60, marked as predicted from code and to be confirmed on the first run | Decided 2026-12-19, as recommended |
| 3 | When does the Haxall lane land? | v0.11, before the Haystack driver build | Decided 2026-12-19, as recommended |

## Sources

- [haxall/haxall](https://github.com/haxall/haxall) at `a21237a`: `LICENSE`, `readme.md`, `docker/Dockerfile`, `src/ext/hxApi`, `src/core/auth`, `src/core/hxm/fan/HxWatches.fan`, `src/ext/hxPoint`, `src/xeto/hx.doc.haxall` (Setup, ChangeLog, Security)
- [Haxall Setup](https://haxall.io/doc/docHaxall/Setup)
- [Haystack Ops](https://project-haystack.org/doc/docHaystack/Ops), [HTTP API](https://www.project-haystack.org/doc/HttpApi), [Auth](https://www.project-haystack.org/doc/docHaystack/Auth)
- [Project-Haystack/xeto](https://github.com/Project-Haystack/xeto), `src/xeto/ph/enums.xeto` (`CurStatus`)
- [rusty-haystack](https://github.com/jscott3201/rusty-haystack) at `bda6630`: `haystack-client/src/client.rs`, `auth.rs`, `transport/http.rs`, `h5.rs`
- Kelva design notes in the kelva repository: `docs/design/simulation-bench.md`, `docs/design/driver-model.md`
