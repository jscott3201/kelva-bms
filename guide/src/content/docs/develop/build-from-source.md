---
title: Build from source
description: Build the Kelva node, its web workspace and this guide, and run the checks CI runs.
---

Build Kelva from a clone of its repository and run the same checks CI runs.

## Before you start

Install these:

| Tool | Version | Used for |
| --- | --- | --- |
| [rustup](https://rustup.rs) | Any; it installs the toolchain pinned in `rust-toolchain.toml` | The node |
| [Node.js](https://nodejs.org) | 22.24.0, pinned in `.node-version`; a later release also works | The web workspace and this guide |
| Python | 3.11 or later | Repository checks |
| [cargo-nextest](https://nexte.st) | Current | Rust tests |
| [cargo-deny](https://github.com/EmbarkStudios/cargo-deny) | Current | Licence and advisory checks |

You also need git, a C compiler, curl and `uuidgen`. On Debian and Ubuntu, this line installs them:

```bash
sudo apt update && sudo apt install git build-essential curl uuid-runtime
```

## Fetch the source

Fetch the newest release, which this guide describes, and go into its folder:

```bash
git clone --branch v0.2.0 https://github.com/jscott3201/kelva-bms.git
cd kelva-bms
```

To work on Kelva, clone `development` instead, as
[CONTRIBUTING.md](https://github.com/jscott3201/kelva-bms/blob/development/CONTRIBUTING.md#build-and-test) says.

## Build and check

1. From the repository root, run every check CI runs:

   ```bash
   bash .agents/gate.sh
   ```

   The last line reads `Gate OK (all).` when every check passes.

2. Run the node:

   ```bash
   cargo run -p kelva-node -- --version
   ```

   It prints its version and exits.

## Run the checks as root

The checks pass as root too, for example in a container. The node itself never runs as root, so
its tests start it as user 65534 (nobody) instead.

- One more test runs as root: it checks that the node refuses to start as root.
- A line before `Gate OK` says whether the node's refusal of root was tested. It is tested only
  when the checks run as root.
- User 65534 must be able to reach the build and the temporary folder. If it cannot, the node's
  tests fail with one line that says so. Run the checks as a user that is not root.

## Work on the web workspace

The web workspace in `web/` is the browser workspace that the node is meant to serve. The node does not serve
it yet. Its checks run on Node 22.24.0, the release that `.node-version` pins.

1. Install its packages:

   ```bash
   cd web
   npm ci
   ```

   Each workspace's `.npmrc` sets `engine-strict`, so npm refuses to install on a Node release older
   than 22.24.0. A later release installs, and the gate says that it differs.

2. Check the types and run the tests:

   ```bash
   npm run typecheck
   npm test
   ```

3. Lint the code and check its formatting:

   ```bash
   npm run lint
   ```

   It fails on any ESLint warning, and on any file that Prettier would rewrite.

4. Rewrite the formatting of every file:

   ```bash
   npm run format
   ```

5. Before you open a pull request, run the web part of the gate from the repository root. It also
   checks the licences of the workspace's packages and the guide's:

   ```bash
   bash .agents/gate.sh web
   ```

Every package must be under a licence in the list in `deny.toml`. A tool that runs only while
building may also use a licence listed in `npm-licences.json`, at the repository root. Name the tool
there, with its reason.

## Work on this guide

1. Install the guide's packages and start the preview:

   ```bash
   cd guide
   npm ci
   npm run dev
   ```

2. Open the address it prints. Pages reload as you save.
3. Before you open a pull request, run the web part of the gate from the repository root. It
   builds the guide, and a broken link between pages fails it:

   ```bash
   bash .agents/gate.sh web
   ```
