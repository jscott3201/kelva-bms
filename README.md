# Kelva

Kelva is an open building automation platform for energy, HVAC and smart buildings. This
repository is the **site node**: one binary that supervises a building's existing field
controllers, built on the [Open Control Engine](https://github.com/jscott3201/open-control-engine),
the [Open Control Library](https://github.com/jscott3201/open-control-library) and the
[Open Control Ontology](https://github.com/jscott3201/open-control-ontology), with
[rusty-bacnet](https://github.com/jscott3201/rusty-bacnet) as its first field protocol.

**Status: scaffold.** Most crates are placeholders, the node only reports its version and the
`kelva` tool only prints new ids. Nothing here is fit to run a building, and no surface is stable
before 1.0.

## Layout

| Path | Purpose |
| --- | --- |
| `crates/kelva-base` | The bottom crate: entity ids, the register of their prefixes and the clock port. |
| `crates/kelva-points` | Point identity, samples, the latest-value table and the command claim ledger. |
| `crates/kelva-drivers` | The driver contract and the compiled-in field protocol drivers. |
| `crates/kelva-model` | The site model: typed tables, drafts and published revisions. |
| `crates/kelva-runtime` | The control runtime that hosts engine instances. |
| `crates/kelva-alarms`, `-history`, `-schedules`, `-faults` | The site services. |
| `crates/kelva-api` | The one API of the node. |
| `crates/kelva-node` | The node binary. |
| `crates/kelva-cli` | The `kelva` command line tool. |
| `bench/crates/` | The simulation bench: simulated devices that only tests use. |
| `web/` | The web workspace (React and Vite), served by the node binary. |
| `guide/` | The user guide (Astro Starlight), to be served by the node binary at `/help/`. |

## Build and check

You need rustup (the toolchain is pinned in `rust-toolchain.toml`), Node 22 (22.23.4 or later),
Python 3.11 or later, [cargo-nextest](https://nexte.st) and
[cargo-deny](https://github.com/EmbarkStudios/cargo-deny).

```bash
bash .agents/gate.sh   # everything CI runs
cargo run -p kelva-node -- --version
```

Contributors and coding agents start with [`AGENTS.md`](AGENTS.md).

## Licence

Licensed under either of [Apache License, Version 2.0](LICENSE-APACHE) or
[MIT licence](LICENSE-MIT) at your option. Unless you explicitly state otherwise, any contribution
intentionally submitted for inclusion in this work by you, as defined in the Apache-2.0 licence,
shall be dual licensed as above, without any additional terms or conditions.
