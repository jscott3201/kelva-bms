---
name: kelva-upstream-ask
description: "What to do when Kelva work needs a change in the engine, library, ontology or a protocol stack (rusty-bacnet, rusty-haystack, rusty-modbus). Use as soon as you find yourself wanting to patch, fork or work around another repository."
---

# Asking another repository for a change

Kelva consumes the engine, library, ontology and protocol stacks at a pinned commit and never
copies their code (`AGENTS.md`, Pinned dependencies). When your issue needs something they do not
offer:

1. **Do not patch it here.** No vendored copy, no fork, no wrapper that changes their behaviour, no
   reaching into a private module.
2. **Check it is not already there or asked for.** Read the pinned version's docs and tests, and
   search that repository's open issues (`gh api -X GET search/issues -f q='repo:<owner>/<repo> <terms>'`).
   For rusty-modbus, read "What Kelva needs from rusty-modbus" in the design note
   `driver-binding` first: it is the one list, and the design lead adds a new need to it.
3. **Write the ask** in your report to the lead, in this shape:
   - **Repository** and the crate or file it concerns.
   - **What**: the smallest change that would serve Kelva, as a behaviour or an interface.
   - **Why**: the Kelva need in technical terms, and which `AIO-n` waits on it.
   - **Evidence**: the pinned commit you read, the file and line, what you tried.
   - **Meanwhile**: whether your issue can land without it (and how), or is blocked.
4. **Keep it public-safe.** Those repositories and their trackers are public: technical content
   only. The text that goes out names neither Kelva nor an `AIO-n`, and carries no private link, no
   absolute path and no product or business detail. Say "a host" where you mean the node.

The build lead hands the ask to Kelva's design lead, who passes it to that project and brings the
answer back (owner, 2026-12-22). Neither you nor the build lead writes in that project's tracker. The
build lead puts the ask on the Kelva issue that waits on it, as a comment with the label `Needs design`,
and records the blocker there once the ask has a number. News for that project, and an ask that is
dropped, go the same way.

An engine or library change reaches Kelva only through a pin advance, which is its own issue. The
protocol stacks belong to the owner: work in them happens under an issue there, by that repository's
own process.
