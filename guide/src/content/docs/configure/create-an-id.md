---
title: Create an id
description: Print a new id for a piece of equipment, a space or anything else in a site.
sidebar:
  order: 2
---

`kelva id new` prints a new id for something you add to a site, such as a piece of equipment. It
works offline and needs no running node.

An id names one thing for good. It stays the same when that thing is renamed, moved or given a new
address, so never reuse one for something else.

## Print an id

1. Build the `kelva` tool from the repository root. You need the toolchain from
   [Build from source](/develop/build-from-source/).

   ```bash
   cargo build -p kelva-cli
   ```

2. List the prefixes, and find the one for the kind of thing you are adding:

   ```bash
   target/debug/kelva --help
   ```

   A prefix is two letters: `eq` is equipment, `sp` is a space and `pt` is a point.

3. Print an id with that prefix:

   ```bash
   target/debug/kelva id new eq
   ```

   It prints one line of JSON:

   ```json
   {"id":"eq_01arz3ndektsv4rrffq69g5fav"}
   ```

Every run prints a different id. An id is always 29 characters: the prefix, `_`, and 26 lower-case
letters and digits. Copy it exactly, because upper case is refused.

## If it fails

On failure the command prints nothing on standard output, says why on standard error, and exits
with code 2. After an unknown prefix, the message lists the valid ones.

The current time is part of an id. If the message says the time is out of range, set the
computer's clock and run the command again.
