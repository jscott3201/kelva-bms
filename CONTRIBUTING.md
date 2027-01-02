# Contributing to Kelva

Bug reports, ideas, tests, documentation and focused patches are welcome. The [README](README.md) says
what Kelva is and what runs today. Kelva is being built to command equipment in buildings, so a change
needs tests that cover what can go wrong, and the review looks there first.

**Kelva is not ready for a building.** Never test a change on a real building or its equipment.

## Report a problem or an idea

- **A bug or an idea:** open an [issue](https://github.com/jscott3201/kelva-bms/issues/new/choose). For an
  idea, start with what you are trying to do in your building or your software.
- **A security vulnerability:** never in a public issue. Follow the
  [security policy](SECURITY.md).

Leave out passwords, keys, network addresses and names from a real site. Everything in an issue is
public.

The maintainers plan in a private tracker. You may see its numbers,
such as `AIO-67`, in the code and the documents. You never need access to it: what concerns your issue
is said on the issue.

## Before you write code

1. For anything larger than a small fix, open an issue first and wait for an answer. It saves you from
   building something the design rules out.
2. Read [`AGENTS.md`](AGENTS.md). It has the layout crate by crate and the standing rules, for people
   and coding agents alike. Where it speaks of the lead, the specialists or their issues, it describes
   how the maintainers work. The steps on this page are yours.
3. Read [How Kelva works](guide/src/content/docs/product/how-kelva-works.md), and for anything near a command
   [What Kelva may write to equipment](guide/src/content/docs/product/what-kelva-may-write.md). The rules for each part
   of the code are in [`.claude/rules/`](.claude/rules/), one file for each layer. When a rule leaves your question
   open, ask on the issue, and the answer goes there.

Some work belongs elsewhere. Fault rules and sequences live in the
[Open Control Library](https://github.com/jscott3201/open-control-library), control execution in the
[Open Control Engine](https://github.com/jscott3201/open-control-engine), and the BACnet protocol in
[rusty-bacnet](https://github.com/jscott3201/rusty-bacnet).

## Find your way around

| Path | What is there |
| --- | --- |
| [`crates/`](crates/) | The site node, the `kelva` tool and the parts they are made of, in Rust |
| [`bench/`](bench/) | The simulated controllers, for tests only |
| [`web/`](web/) | The web workspace, in React and TypeScript |
| [`guide/`](guide/) | The user guide. Each page arrives with the feature it describes |
| [`docs/design/`](docs/design/README.md) | The list of the design notes, which the maintainers keep elsewhere. It says where to read them as of v0.2.0 |

## Build and test

A clone without a tag starts on `development`, where the next version is built. The README and the guide
fetch the newest release instead, so clone for your work like this:

```bash
git clone https://github.com/jscott3201/kelva-bms.git
cd kelva-bms
```

[Build from source](guide/src/content/docs/develop/build-from-source.md) lists the tools you need. One
script, the gate, runs every check that GitHub runs on a pull request:

```bash
bash .agents/gate.sh            # everything
bash .agents/gate.sh hygiene    # the rules for files, dependencies and documents
bash .agents/gate.sh lint       # Rust: format, lints and API documentation
bash .agents/gate.sh clocks     # the end of lint: no clock is read around the node's own
bash .agents/gate.sh test       # Rust: the tests
bash .agents/gate.sh web        # the web workspace and the guide
```

No test needs a building or a real controller. The simulated controller in `bench/crates/` stands in
for one, and it can stop answering or lose its replies. [`docs/testing.md`](docs/testing.md) says how
tests are laid out and kept fast.

## Open a pull request

1. Fork the repository and branch from `development`. `main` only takes releases. Name the branch for
   its part and what it does, such as `points/latest-value-table`.
2. Keep it to one outcome. Give it a title such as `fix(drivers): report a device that stops
   answering`, and link its issue with `Fixes #123`.
3. Test the cases that go wrong: bad input, a stale or missing value, a lost device, a restart.
4. Keep each source file to 700 lines of code, tests included. Comments, documentation and blank lines
   do not count. The gate refuses a longer file.
5. For a change that a user or a caller can see, add a changelog fragment, one short file in
   [`changelog.d/`](changelog.d/README.md) that says what changed, and update its page in the
   [guide](guide/README.md). Correct any sentence of the [README](README.md) that your change makes untrue.
6. Run the gate on your last commit, and paste the end of its output into the pull request.

A maintainer reviews it and merges it once the check named `CI OK` is green. The checks wait until a
maintainer has read the change and starts them, again after each push, so run the gate yourself first.

## Standards and manuals

ASHRAE standards and guidelines (BACnet, Guideline 36, Standard 231, 223P) and IEC and ISO standards
are copyrighted. Describe what a standard asks for in your own words and name the clause. Never paste
its text, tables or figures into code, documents, issues or pull requests.

The same holds for a manufacturer's manual, data sheet, register list or MIB file. State the facts
about a device in your own form. Numbers, units, register addresses, fault codes and the names that
the device reports or its MIB file defines are written as they are. Write any description in your
own words.

## Licence

Kelva is licensed under MIT or Apache-2.0, at the user's choice. Unless you say otherwise, what you
contribute is licensed the same way, as the [README](README.md#licence) sets out.
