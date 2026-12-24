---
paths:
  - "crates/kelva-cli/**"
---

# kelva-cli: the kelva command line tool

Source: [`engineering-commissioning.md`](../../docs/design/engineering-commissioning.md),
[`terminal-screens.md`](../../docs/design/terminal-screens.md) (AIO-388),
[`agent-experience.md`](../../docs/design/agent-experience.md) (AIO-569) and the owner decisions
recorded on them. If a rule here disagrees with a note or a later decision, the note wins: tell the
lead so this file is corrected.

## The command line tool

- `kelva-cli` builds `kelva`, the tool for people and scripts. It depends on `kelva-base` only and
  sits beside `kelva-node`: neither depends on the other, and it never opens the node store.
- It prints one JSON document on stdout and text for a person on stderr, and exits 0 (yes), 1 (no) or
  2 (error), as [`engineering-commissioning.md`](../../docs/design/engineering-commissioning.md) says.
  The JSON carries the problem document's `code` and an `outcome` of refused, failed or unknown, so an
  agent driving the terminal branches on the same codes as `/mcp`. Run with an agent credential, the
  agent is the principal.
- `clap` reads the arguments from v0.4 on (owner, 2026-12-23, AIO-814). The tool writes the answer to a wrong argument
  itself: JSON on stdout (code `wrong_argument`, outcome refused), text on stderr, exit code 2. Clean the
  typed values in clap's text with the character classes in `kelva-base`, since it repeats them, control characters
  included. `--help` and `--version` print text on stdout and exit 0.
- `kelva login` signs a person in through the browser: over a loopback address with PKCE on the same computer, with
  a device code only where there is no browser or when asked. The session is theirs and carries their origin and, on a remote road, a fresh second factor (v0.4, AIO-814). `kelva settings list`,
  `explain` and `change` (same issue) call the three settings operations and nothing else; bounds, direction and rights are the node's, and a refusal prints the node's reason code.
- Terminal screens (`kelva setup`, `kelva console`, `kelva diag watch`) sit behind the `tui` feature,
  on by default. They never write to equipment, have a plain or JSON twin, clean all device text, work
  at 80 by 24, obey `NO_COLOR` and give the terminal back after a panic. `kelva-node` gains no
  terminal crates. Ratatui comes in with `default-features = false` and crossterm only; each screen
  has `TestBackend` snapshot tests at 80 by 24 and a wide size, and a test that it and its plain
  twin show the same facts. The plain twin is the usual output: JSON on stdout, text on stderr.
  Screen text is cleaned again with the same character classes as `FieldText`, kept in `kelva-base`,
  capped at 256 bytes and shown as data, never inside the node's own sentences. Every client call has
  a time and size limit with a typed refusal. Tests drive the event loop with scripted keys against a
  fake node (stale, gone, refusing, flooding, stalling) and property-test the sanitiser.
- `kelva mcp connect` bridges a stdio agent host to the node's `/mcp`: it holds the agent's renewal
  secret (from an environment variable or a file, never an argument), renews the access token, and
  holds no tools, caches nothing and answers nothing itself.

## Later releases, in their notes

| Release | What | Note |
| --- | --- | --- |
| v0.4 Serve | `kelva certs list` and `show`, from the key register | [`certificates-and-keys.md`](../../docs/design/certificates-and-keys.md) |
| v0.12 First release | Checking a release on the laptop, with the verifier in `kelva-base` | [`releases-and-channels.md`](../../docs/design/releases-and-channels.md) |
| v0.16 Integrate | `kelva authority`: the site authority on the laptop, its console and its renewal rounds | [`certificates-and-keys.md`](../../docs/design/certificates-and-keys.md), [`certificate-tooling.md`](../../docs/design/certificate-tooling.md) |
