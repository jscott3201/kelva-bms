# Contributing to Kelva

Bug reports, ideas, tests, documentation and focused patches are welcome. Kelva is being built to
command equipment in buildings, so a change needs tests that cover what can go wrong, and the review
looks there first.

## Report a problem or an idea

- **A bug or an idea:** open an [issue](https://github.com/jscott3201/kelva/issues/new/choose). For an
  idea, start with what you are trying to do in your building or your software.
- **A security vulnerability:** never in a public issue. Follow the
  [security policy](SECURITY.md).

Leave out passwords, keys, network addresses and names from a real site. Everything in an issue is
public.

The maintainers plan in a private tracker that syncs with the GitHub issues. You may see its numbers,
such as `AIO-67`, in the code and the documents. You never need access to it: what concerns your issue
is said on the issue.

## Before you write code

1. For anything larger than a small fix, open an issue first and wait for an answer. It saves you from
   building something the design rules out.
2. Read [`AGENTS.md`](AGENTS.md). It has the layout crate by crate and the standing rules, for people
   and coding agents alike. Where it speaks of the lead, the specialists or their issues, it describes
   how the maintainers work. The steps on this page are yours.
3. Read the note in [`docs/design/`](docs/design/README.md) behind the part you change. Each crate
   names its note at the top of its `lib.rs`.

Some work belongs elsewhere. Fault rules and sequences live in the
[Open Control Library](https://github.com/jscott3201/open-control-library), control execution in the
[Open Control Engine](https://github.com/jscott3201/open-control-engine), and the BACnet protocol in
[rusty-bacnet](https://github.com/jscott3201/rusty-bacnet).

## Build and test

[Build from source](guide/src/content/docs/develop/build-from-source.md) lists the tools you need. One
script runs every check that CI runs:

```bash
bash .agents/gate.sh            # everything
bash .agents/gate.sh hygiene    # one part: hygiene, rust, lint, test or web
```

No test needs a building or a real controller. The simulated controller in `bench/crates/` stands in
for one, and it can stop answering or lose its replies.

## Open a pull request

1. Fork the repository and branch from `development`. `main` only takes releases.
2. Keep it to one outcome, and link its issue with `Fixes #123`.
3. Test the cases that go wrong: bad input, a stale or missing value, a lost device, a restart.
4. For a change that a user or a caller can see, add a fragment in
   [`changelog.d/`](changelog.d/README.md) and update its page in the [guide](guide/README.md).
5. Run the gate on your last commit, and paste the end of its output into the pull request.

A maintainer reviews it and merges it once `CI OK` is green. The first time you contribute, the checks
may wait until a maintainer starts them.

## Standards

BACnet (ASHRAE 135), Guideline 36 and ASHRAE 223P are copyrighted. Describe what a standard asks for in
your own words and name the clause. Never paste its text, tables or figures into code, documents,
issues or pull requests.

## Licence

Kelva is licensed under MIT or Apache-2.0, at the user's choice. Unless you say otherwise, what you
contribute is licensed the same way, as the [README](README.md#licence) sets out.
