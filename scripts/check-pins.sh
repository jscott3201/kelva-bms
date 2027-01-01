#!/usr/bin/env bash
# The engine pin follows the library pin. ENGINE_PIN holds one 40-hex commit, the manifests hold one
# library commit, and the library's own ENGINE_PIN file at that commit must name the same engine:
# every rule's stamp, content id and snapshot holds for one engine version. The BACnet stack's crates
# are one set too: every manifest entry names the same commit of it, and so does the constant that a
# site revision takes it from, because the stack does not say its own commit.
#
#   bash scripts/check-pins.sh               every check; needs cargo (gate lint)
#   bash scripts/check-pins.sh --manifests   the checks that only read this tree (gate hygiene)
#   bash scripts/check-pins.sh --self-test   check the rules below against fixed cases (gate hygiene)
#
# The library's pin is read from git, at the commit the manifests name, in the checkout cargo
# resolved. The folder's own file is not trusted: a source replacement can point cargo at an edited
# copy that still reports the pinned commit. Reading it needs cargo and, once per commit, the
# network, so it runs in the lint part, which fetches the library anyway; hygiene needs neither.
# Every file that can break the equality turns that part's lane on, and the self-test holds
# scripts/ci-lanes.sh to it. A pin that cannot be read is a failure.
set -euo pipefail
# With CDPATH set, cd looks for a relative folder there first, and prints the one it took.
unset CDPATH
self=$(cd "$(dirname "$0")" && pwd)/$(basename "$0")

fail() { echo "FAIL: $1" >&2; exit 1; }

# Manifests are read with the standard library's TOML parser, which Python has had since 3.11.
python3 -I -c 'import tomllib' 2>/dev/null || fail 'the pin check needs Python 3.11 or later'

# read_pin <file> <what it is>: prints the commit, or fails.
read_pin() {
  local pin
  [[ -f $1 ]] || fail "$2 is missing"
  pin=$(cat "$1")
  [[ $pin =~ ^[0-9a-f]{40}$ ]] || fail "$2 is not one 40-hex commit"
  # Compared as a number: macOS pads the count with spaces.
  [[ $(wc -l < "$1") -eq 1 ]] || fail "$2 must be one line"
  echo "$pin"
}

# dependencies manifests <pin>: refuses an engine, library or BACnet stack entry in any manifest that
#   is not a git dependency at the pinned commit, however the entry is written.
# dependencies resolved <pin>: the same for the packages cargo resolved, which also covers an
#   override no manifest shows. Prints the library's commit, then the directory of its checkout.
dependencies() {
  python3 -I - "$@" <<'PY'
import json
import os
import re
import subprocess
import sys
import tomllib

ENGINE = "https://github.com/jscott3201/open-control-engine"
LIBRARY = "https://github.com/jscott3201/open-control-library"
BACNET = "https://github.com/jscott3201/rusty-bacnet"
# Where the driver states the commit of the BACnet stack for the site revisions.
STATED = "crates/kelva-drivers/src/bacnet.rs"


def repository(package, *places):
    """The pinned repository a package belongs to, by its name or by where it comes from."""
    places = " ".join(places).lower()
    if package.startswith("oce-") or "open-control-engine" in places:
        return ENGINE
    if package == "open-control-library" or "open-control-library" in places:
        return LIBRARY
    if package.startswith("bacnet-") or "rusty-bacnet" in f"{package} {places}":
        return BACNET
    return None


def entries(node, trail=()):
    """Every key of a manifest with its value. No table kind is special, so an entry is found in a
    target, workspace or patch table, and in an inline, dotted or multi-line one, alike."""
    for item in node if isinstance(node, list) else ():
        yield from entries(item, trail)
    for key, value in node.items() if isinstance(node, dict) else ():
        yield (*trail, key), value
        yield from entries(value, (*trail, key))


def defect(spec, url, pin):
    """What is wrong with one entry, or None. A pin of None accepts any full commit."""
    if isinstance(spec, str) or "git" not in spec:
        return f"is not a git dependency on {url}"
    for key in ("tag", "branch", "path"):
        if key in spec:
            return f"uses '{key}': name the commit with 'rev' alone"
    if spec["git"] != url:
        return f"must spell its source {url}"
    if "rev" not in spec:
        return "has no 'rev'"
    if pin is not None and spec["rev"] != pin:
        return "has a 'rev' other than ENGINE_PIN"
    if not re.fullmatch("[0-9a-f]{40}", str(spec["rev"])):
        return "has a 'rev' that is not one 40-hex commit"
    return None


def manifests(pin):
    """The findings in this tree's manifests, and the commits they name of each repository."""
    listed = subprocess.run(
        ["git", "ls-files", "-z", "--cached", "--others", "--exclude-standard", "--",
         "Cargo.toml", "*/Cargo.toml"],
        stdout=subprocess.PIPE, check=True,
    ).stdout.decode().split("\0")
    found, commits = [], {ENGINE: set(), LIBRARY: set(), BACNET: set()}
    for path in sorted({path for path in listed if path and os.path.exists(path)}):
        try:
            with open(path, "rb") as file:
                manifest = tomllib.load(file)
        except (tomllib.TOMLDecodeError, UnicodeDecodeError) as error:
            found.append(f"{path}: cannot be read as TOML: {error}")
            continue
        for trail, spec in entries(manifest):
            if not isinstance(spec, (dict, str)):
                continue
            fields = spec if isinstance(spec, dict) else {}
            package = str(fields.get("package", trail[-1]))
            url = repository(package, trail[-1], str(fields.get("git", "")))
            if url is None:
                continue
            # An inherited entry names no source: the root manifest's does, and is checked there.
            if fields.get("workspace") is True and "git" not in fields:
                continue
            wrong = defect(spec, url, pin if url == ENGINE else None)
            if wrong:
                found.append(f"{path}: {'.'.join(trail)} {wrong}")
            else:
                commits[url].add(spec["rev"])
    return found, {url: sorted(named) for url, named in commits.items()}


def misstated(commit):
    """What is wrong with the constant that states the BACnet stack's commit, or None.

    The name may stand in the file once, and only in that line. So a comment with the right commit cannot hide a
    constant, a static or a re-export that names another. This reads text and not Rust: it does not see a name that
    a `*` import brings in.
    """
    try:
        with open(STATED, encoding="utf-8") as file:
            source = file.read()
    except (OSError, UnicodeDecodeError):
        source = ""
    values = re.findall(r'^pub const STACK_COMMIT: &str = "([0-9a-f]{40})";$', source, re.M)
    if len(values) != 1 or len(re.findall(r"\bSTACK_COMMIT\b", source)) != 1:
        return ("must state the BACnet stack's commit once, on a line of its own: "
                'pub const STACK_COMMIT: &str = "<40-hex commit>";')
    if values[0] != commit:
        return f"states {values[0]} as the BACnet stack's commit, and the manifests name {commit}"
    return None


def resolved(pins):
    """The findings in the packages cargo resolved, and the library's checkout directories."""
    try:
        run = subprocess.run(
            ["cargo", "metadata", "--locked", "--all-features", "--format-version", "1"],
            stdout=subprocess.PIPE,
        )
    except OSError as error:
        sys.exit(f"FAIL: the library's engine pin cannot be read without cargo: {error}")
    if run.returncode != 0:
        sys.exit("FAIL: the library's engine pin cannot be read: cargo metadata failed")
    found, checkouts = [], []
    for package in json.loads(run.stdout)["packages"]:
        source = package["source"] or "a local path"
        url = repository(package["name"], source)
        if url is None:
            continue
        rev = pins[url]
        if source != f"git+{url}?rev={rev}#{rev}":
            found.append(f"cargo resolves {package['name']} from {source}, not {url} at {rev}")
        elif url == LIBRARY:
            checkouts.append(os.path.dirname(package["manifest_path"]))
    return found, checkouts


def refuse(found):
    if found:
        sys.exit("FAIL: a pinned dependency is not at its pin:\n" + "\n".join(found))


mode, pin = sys.argv[1:]
found, commits = manifests(pin)
refuse(found)
library, bacnet = commits[LIBRARY], commits[BACNET]
if len(library) != 1:
    sys.exit(f"FAIL: the manifests must name one library commit, and name {len(library)}: "
             + (", ".join(library) or "no manifest takes the library as a git dependency"))
if len(bacnet) > 1:
    sys.exit(f"FAIL: the manifests must name one BACnet stack commit, and name {len(bacnet)}: "
             + ", ".join(bacnet))
wrong = misstated(bacnet[0]) if bacnet else None
if wrong:
    sys.exit(f"FAIL: {STATED} {wrong}")
if mode == "resolved":
    pins = {ENGINE: pin, LIBRARY: library[0], BACNET: bacnet[0] if bacnet else "no commit"}
    found, checkouts = resolved(pins)
    refuse(found)
    if len(checkouts) != 1:
        sys.exit("FAIL: the library's engine pin cannot be read: "
                 f"cargo resolves {len(checkouts)} library packages, not one")
    print(library[0], checkouts[0], sep="\n")
PY
}

# Set on the last line of what has an EXIT trap. After an error of `set -u`, bash 3.2 gives such a trap the
# status 0, so each trap here ends red when this is not set.
finished=

check() { # check <manifests|resolved>
  local pin library commit blob theirs
  # In a hook GIT_DIR names this repository, and git would look for the library's commit in it.
  # A person's other variables stay: cargo may need them to fetch the library.
  # shellcheck disable=SC2046 # one name a word
  unset $(git rev-parse --local-env-vars)
  cd "$(git rev-parse --show-toplevel)"
  pin=$(read_pin ENGINE_PIN ENGINE_PIN)
  library=$(dependencies "$1" "$pin")
  if [[ $1 == manifests ]]; then
    echo "Engine, library and BACnet stack dependencies are at their pins (engine $pin)."
    return
  fi
  commit=${library%%$'\n'*} library=${library#*$'\n'}
  blob=$(mktemp)
  # Expanded now: blob is local to this function.
  # shellcheck disable=SC2064
  trap "rm -f '$blob'; [[ \$finished == yes ]] || exit 1" EXIT
  git -C "$library" show "$commit:ENGINE_PIN" > "$blob" ||
    fail "the library's ENGINE_PIN cannot be read from commit $commit in $library"
  theirs=$(read_pin "$blob" "the library's ENGINE_PIN")
  [[ $theirs == "$pin" ]] ||
    fail "ENGINE_PIN is $pin, but the pinned library is verified on engine $theirs"
  echo "Engine pin equals the library's ($pin)."
  finished=yes
}

# Shuts the machine's git out of the self-test: the repository that GIT_DIR names in a hook, and a
# person's settings (signing, hooks, an ignore file). First it points git at an empty repository, at an
# index that is not there and at settings that refuse a commit, so the self-test fails without the lines
# that drop them.
isolate_git() { # isolate_git <scratch folder>
  local name
  mkdir "$1/machine"
  printf '#!/bin/sh\necho "FAIL: check-pins: the self-test runs with the git settings of the machine" >&2\nexit 1\n' \
    > "$1/machine/pre-commit"
  chmod +x "$1/machine/pre-commit"
  printf '[commit]\ngpgSign = true\n[tag]\ngpgSign = true\n[core]\nhooksPath = "%s"\n' "$1/machine" \
    > "$1/machine/settings"
  # With GIT_DIR set, git init makes no repository here and writes to the one that GIT_DIR names.
  export GIT_DIR=$1/decoy
  (unset "${!GIT_@}" && GIT_CONFIG_GLOBAL=/dev/null GIT_CONFIG_NOSYSTEM=1 git init -q "$1/elsewhere")
  [[ ! -e $1/decoy ]] || {
    echo 'FAIL: check-pins: git init wrote to the repository that GIT_DIR named' >&2
    exit 1
  }
  export GIT_DIR=$1/elsewhere/.git GIT_INDEX_FILE=$1/index-of-the-machine
  export GIT_CONFIG_GLOBAL=$1/machine/settings

  # Every variable of git, not only those of `git rev-parse --local-env-vars`: a template folder has
  # hooks too. The one that names the settings is not dropped but set, or git would read ~/.gitconfig.
  for name in "${!GIT_@}"; do
    [[ $name == GIT_CONFIG_GLOBAL ]] || unset "$name"
  done
  # Settings of its own, not none: with none, git still reads `ignore` and `attributes` in ~/.config/git.
  printf '[core]\nexcludesFile = /dev/null\nattributesFile = /dev/null\n' > "$1/settings"
  export GIT_CONFIG_GLOBAL=$1/settings GIT_CONFIG_NOSYSTEM=1 GIT_ATTR_NOSYSTEM=1
}

# Runs when the self-test ends, however it ends.
leave() { # leave <scratch folder>
  local status=$? elsewhere=$1/elsewhere/.git
  if [[ $status == 0 && $finished != yes ]]; then
    echo 'FAIL: check-pins: the self-test ended early, and the cases after that did not run' >&2
    status=1
  fi
  if [[ ! -d $elsewhere ]]; then
    echo 'FAIL: check-pins: the self-test ended before its throwaway repository was made' >&2
    status=1
  elif [[ -e $1/index-of-the-machine || $(git --git-dir="$elsewhere" rev-list --all --count) != 0 ||
    -n $(git --git-dir="$elsewhere" for-each-ref) ]]; then
    echo 'FAIL: check-pins: the self-test wrote to the repository or the index that a hook names' >&2
    status=1
  fi
  rm -rf "$1"
  exit "$status"
}

# Each case is a scratch repository with a stub cargo, so no case needs a toolchain or the network.
self_test() {
  local tmp failed=0 pin other commit engine library bacnet on_other no_pin empty_pin output once
  tmp=$(mktemp -d)
  # Expanded now: tmp is local to this function.
  # shellcheck disable=SC2064
  trap "leave '$tmp'" EXIT
  isolate_git "$tmp"
  pin=$(printf 'a%.0s' {1..40}) other=$(printf 'b%.0s' {1..40})
  engine=https://github.com/jscott3201/open-control-engine
  library=https://github.com/jscott3201/open-control-library
  bacnet=https://github.com/jscott3201/rusty-bacnet

  mkdir "$tmp/bin"
  cat > "$tmp/bin/cargo" <<'STUB'
#!/usr/bin/env bash
[[ " $* " == *' --locked '* ]] || { echo 'stub cargo: called without --locked' >&2; exit 101; }
cat resolved.json 2>/dev/null || { echo 'stub cargo: offline' >&2; exit 101; }
STUB
  mkdir "$tmp/old-python"
  printf '#!/usr/bin/env bash\nexit 1\n' > "$tmp/old-python/python3"
  chmod +x "$tmp/bin/cargo" "$tmp/old-python/python3"

  # The library's checkout, with a commit for each pin a case needs.
  library_commit() { # library_commit <name>: commits the folder as it is and prints the commit
    git -C "$tmp/library" add -A
    git -C "$tmp/library" -c user.name=gate -c user.email=gate@invalid commit -q --allow-empty -m "$1"
    git -C "$tmp/library" rev-parse HEAD
  }
  git init -q "$tmp/library"
  no_pin=$(library_commit no-pin)
  : > "$tmp/library/ENGINE_PIN"
  empty_pin=$(library_commit empty-pin)
  echo "$other" > "$tmp/library/ENGINE_PIN"
  on_other=$(library_commit on-another-engine)
  echo "$pin" > "$tmp/library/ENGINE_PIN"
  commit=$(library_commit on-the-engine-pin)

  # stated <commit>...: the driver's source states each of these as the commit of the BACnet stack.
  stated() {
    mkdir -p crates/kelva-drivers/src
    printf 'pub const STACK_COMMIT: &str = "%s";\n' "$@" > crates/kelva-drivers/src/bacnet.rs
  }

  # A tree every check accepts. A case then breaks one thing in it.
  tree() {
    rm -rf "$tmp/tree" && mkdir -p "$tmp/tree/crates/a" && cd "$tmp/tree"
    git init -q .
    echo "$pin" > ENGINE_PIN
    cat > Cargo.toml <<TOML
[workspace]
members = ["crates/*"]
[workspace.dependencies]
oce-api = { git = "$engine", rev = "$pin" }
open-control-library = { git = "$library", rev = "$commit" }
TOML
    cat > crates/a/Cargo.toml <<'TOML'
[package]
name = "a"
[features]
oce-names = ["oce-api/x"]
[dependencies]
oce-api.workspace = true
open-control-library = { workspace = true, optional = true }
serde = { version = "1", features = ["derive"] }
TOML
    stated "$other"
    resolve "git+$engine?rev=$pin#$pin" "git+$library?rev=$commit#$commit"
  }
  # resolve <engine source> <library source, or null for a path> [library folder] [another package]
  resolve() {
    local source="\"$2\""
    [[ $2 != null ]] || source=null
    cat > resolved.json <<JSON
{"packages": [
  {"name": "a", "source": null, "manifest_path": "$tmp/tree/crates/a/Cargo.toml"},
  {"name": "oce-api", "source": "$1", "manifest_path": "$tmp/engine/Cargo.toml"},
  {"name": "open-control-library", "source": $source, "manifest_path": "${3:-$tmp/library}/Cargo.toml"}
  ${4:+, $4}
]}
JSON
  }
  crate() { cat >> crates/a/Cargo.toml; }
  root() { cat >> Cargo.toml; }
  # root_entry <name> <spec>: replaces an entry of the root manifest.
  root_entry() {
    grep -v "^$1 = " Cargo.toml > edited && mv edited Cargo.toml
    echo "$1 = $2" >> Cargo.toml
  }
  # library_at <commit> [folder]: the library at another commit, in the manifest and as resolved.
  library_at() {
    root_entry open-control-library "{ git = \"$library\", rev = \"$1\" }"
    resolve "git+$engine?rev=$pin#$pin" "git+$library?rev=$1#$1" "${2:-$tmp/library}"
  }

  # want <accepted|text of the refusal> <name> [option]: runs this script on the tree, then resets it.
  want() {
    local want=$1 name=$2 output status=0
    shift 2
    output=$(PATH="$tmp/bin:$PATH" bash "$self" "$@" 2>&1) || status=$?
    if [[ $want == accepted && $status != 0 ]] ||
      [[ $want != accepted && ($status != 1 || $output != *FAIL:*"$want"*) ]]; then
      printf 'FAIL: check-pins %s: want %s, got status %s:\n%s\n' "$name" "$want" "$status" "$output" >&2
      failed=1
    fi
    tree
  }

  tree
  want accepted equal_pins
  want accepted manifests_at_their_pins --manifests
  # The stub cargo refuses a call without --locked, which could resolve what Cargo.lock does not hold.
  want accepted cargo_metadata_runs_locked
  # As a hook starts it, with an index that git cannot read. Not through want, whose next tree would then
  # have no repository of its own.
  output=$(GIT_DIR=$tmp/elsewhere/.git GIT_INDEX_FILE=$tmp/settings PATH="$tmp/bin:$PATH" \
    bash "$self" 2>&1) || {
    printf 'FAIL: check-pins equal_pins_in_a_hook: want accepted, got:\n%s\n' "$output" >&2
    failed=1
  }
  PATH="$tmp/old-python:$PATH" want 'needs Python 3.11 or later' a_python_without_a_toml_parser --manifests

  # The library's pin: a different one, and every way of failing to read it.
  library_at "$on_other"
  want "the pinned library is verified on engine $other" a_library_verified_on_another_engine
  library_at "$on_other"
  echo "$pin" > "$tmp/library/ENGINE_PIN"
  want "the pinned library is verified on engine $other" a_library_checkout_with_an_edited_pin
  echo "$other" > ENGINE_PIN
  root_entry oce-api "{ git = \"$engine\", rev = \"$other\" }"
  resolve "git+$engine?rev=$other#$other" "git+$library?rev=$commit#$commit"
  want "the pinned library is verified on engine $pin" an_engine_pin_advanced_without_the_library
  library_at "$no_pin"
  want "the library's ENGINE_PIN cannot be read from commit $no_pin" a_library_without_a_pin_file
  library_at "$empty_pin"
  want "the library's ENGINE_PIN is not one 40-hex commit" an_empty_library_pin
  # Copies of the library that report the pinned commit: outside any repository, and in the node's.
  mkdir "$tmp/copy"
  echo "$pin" > "$tmp/copy/ENGINE_PIN"
  library_at "$commit" "$tmp/copy"
  want "the library's ENGINE_PIN cannot be read from commit $commit" a_library_folder_outside_a_checkout
  mkdir -p vendor/library
  echo "$pin" > vendor/library/ENGINE_PIN
  library_at "$commit" "$tmp/tree/vendor/library"
  want "the library's ENGINE_PIN cannot be read from commit $commit" a_library_vendored_in_this_tree
  rm resolved.json
  want 'cargo metadata failed' a_library_cargo_cannot_fetch
  echo '{"packages": []}' > resolved.json
  want 'cargo resolves 0 library packages' a_library_cargo_does_not_resolve
  resolve "git+$engine?rev=$pin#$pin" "git+$library?rev=$commit#$commit" "$tmp/library" \
    "{\"name\": \"open-control-library\", \"source\": \"git+$library?rev=$commit#$commit\",
      \"manifest_path\": \"$tmp/library/second/Cargo.toml\"}"
  want 'cargo resolves 2 library packages' two_library_packages_resolved
  resolve "git+$engine?rev=$pin#$pin" null
  want 'cargo resolves open-control-library from a local path' a_library_resolved_from_a_path
  resolve "git+$engine?rev=$pin#$pin" "git+$library?rev=$other#$other"
  want 'cargo resolves open-control-library from' a_library_resolved_at_another_commit

  # ENGINE_PIN itself.
  rm ENGINE_PIN
  want 'ENGINE_PIN is missing' a_missing_engine_pin --manifests
  echo "${pin:0:12}" > ENGINE_PIN
  want 'ENGINE_PIN is not one 40-hex commit' a_short_engine_pin --manifests
  printf '%s' "$pin" > ENGINE_PIN
  want 'ENGINE_PIN must be one line' an_engine_pin_without_a_newline --manifests
  printf '%s\n\n' "$pin" > ENGINE_PIN
  want 'ENGINE_PIN must be one line' an_engine_pin_with_a_second_line --manifests

  # Engine entries that are not at ENGINE_PIN, in each form a manifest can write them.
  crate <<< "oce-bind = { git = \"$engine\", tag = \"v0.12.0\" }"
  want "dependencies.oce-bind uses 'tag'" an_engine_tag --manifests
  crate <<< "oce-bind = { git = \"$engine\", branch = \"development\" }"
  want "dependencies.oce-bind uses 'branch'" an_engine_branch --manifests
  crate <<< "oce-bind = { git = \"$engine\", rev = \"$pin\", tag = \"v0.12.0\" }"
  want "dependencies.oce-bind uses 'tag'" an_engine_tag_beside_the_right_rev --manifests
  crate <<< "oce-bind = { git = \"$engine\", rev = \"$other\" }"
  want "dependencies.oce-bind has a 'rev' other than ENGINE_PIN" a_wrong_engine_rev --manifests
  crate <<< "oce-bind = { git = \"$engine\", rev = \"${pin:0:12}\" }"
  want "dependencies.oce-bind has a 'rev' other than ENGINE_PIN" a_short_engine_rev --manifests
  crate <<< "oce-bind = { git = \"$engine\" }"
  want "dependencies.oce-bind has no 'rev'" an_engine_entry_with_no_rev --manifests
  crate <<< "oce-bind = { git = \"$engine.git\", rev = \"$pin\" }"
  want 'dependencies.oce-bind must spell its source' an_engine_source_spelled_another_way --manifests
  crate <<< "bind = { package = \"oce-bind\", git = \"https://example.com/fork\", rev = \"$pin\" }"
  want 'dependencies.bind must spell its source' a_renamed_engine_fork --manifests
  crate <<< "bind = { git = \"$engine\", rev = \"$other\" }"
  want "dependencies.bind has a 'rev' other than" an_engine_entry_named_by_its_url_only --manifests
  crate <<< 'oce-bind = "0.12"'
  want 'dependencies.oce-bind is not a git dependency' an_engine_crate_from_a_registry --manifests
  crate <<< 'oce-bind = { path = "../../../engine/crates/oce-bind" }'
  want 'dependencies.oce-bind is not a git dependency' an_engine_crate_from_a_path --manifests
  crate <<TOML
[dependencies.oce-bind]
git = "$engine"
rev = "$other"
TOML
  want "dependencies.oce-bind has a 'rev' other than" a_multi_line_table_with_a_wrong_rev --manifests
  crate <<TOML
[dependencies.oce-bind]
git = "$engine"
rev = "$pin"
TOML
  want accepted a_multi_line_table_at_the_pin --manifests
  crate <<TOML
[target.'cfg(unix)'.dev-dependencies]
oce-bind.git = "$engine"
oce-bind.branch = "development"
TOML
  want "dev-dependencies.oce-bind uses 'branch'" dotted_keys_in_a_target_table --manifests
  root <<TOML
[patch."$engine"]
oce-api = { path = "../engine/crates/oce-api" }
TOML
  want "patch.$engine is not a git dependency" a_patched_engine --manifests
  resolve "git+$engine?branch=development#$other" "git+$library?rev=$commit#$commit"
  want 'cargo resolves oce-api from' an_engine_crate_resolved_off_the_pin
  resolve 'registry+https://github.com/rust-lang/crates.io-index' "git+$library?rev=$commit#$commit"
  want 'cargo resolves oce-api from' an_engine_crate_resolved_from_a_registry

  # The library's entry names one commit.
  root_entry open-control-library "{ git = \"$library\", tag = \"v0.3.0\" }"
  want "dependencies.open-control-library uses 'tag'" a_library_tag --manifests
  root_entry open-control-library "{ git = \"$library\", branch = \"development\" }"
  want "dependencies.open-control-library uses 'branch'" a_library_branch --manifests
  root_entry open-control-library "{ git = \"$library\", rev = \"${commit:0:12}\" }"
  want "dependencies.open-control-library has a 'rev' that is not one" a_short_library_rev --manifests
  crate <<< "rules = { git = \"$library\", branch = \"development\" }"
  want "dependencies.rules uses 'branch'" a_library_entry_named_by_its_url_only --manifests
  crate <<< "ocl = { package = \"open-control-library\", git = \"$library\", rev = \"$other\" }"
  want 'must name one library commit, and name 2' two_library_commits --manifests
  grep -v open-control-library Cargo.toml > edited && mv edited Cargo.toml
  want 'no manifest takes the library' no_library_entry --manifests

  # The BACnet stack's entries name one commit of it, in the same shape.
  root <<< "bacnet-types = { git = \"$bacnet\", rev = \"$other\" }"
  crate <<< "bacnet-client = { git = \"$bacnet\", rev = \"$other\" }"
  want accepted bacnet_crates_at_one_commit --manifests
  root <<< "bacnet-types = { git = \"$bacnet\", rev = \"$other\" }"
  crate <<< "bacnet-client = { git = \"$bacnet\", rev = \"$pin\" }"
  want 'must name one BACnet stack commit, and name 2' bacnet_crates_at_two_commits --manifests
  crate <<< 'bacnet-client = "=0.16.0"'
  want 'dependencies.bacnet-client is not a git dependency' a_bacnet_crate_from_a_registry --manifests
  crate <<< "bacnet-client = { git = \"$bacnet\", branch = \"dev\" }"
  want "dependencies.bacnet-client uses 'branch'" a_bacnet_branch --manifests
  crate <<< "bacnet-client = { git = \"$bacnet\", rev = \"$other\", tag = \"v0.16.0\" }"
  want "dependencies.bacnet-client uses 'tag'" a_bacnet_tag_beside_a_rev --manifests
  crate <<< "bacnet-client = { git = \"$bacnet\", rev = \"${other:0:12}\" }"
  want "dependencies.bacnet-client has a 'rev' that is not one" a_short_bacnet_rev --manifests
  crate <<< "wire = { package = \"bacnet-types\", git = \"https://example.com/fork\", rev = \"$other\" }"
  want 'dependencies.wire must spell its source' a_renamed_bacnet_fork --manifests
  root <<TOML
[patch."$bacnet"]
bacnet-types = { path = "../bacnet/crates/bacnet-types" }
TOML
  want "patch.$bacnet is not a git dependency" a_patched_bacnet_stack --manifests
  # The driver's source states that commit, for the site revisions. Without the stack it states nothing.
  rm crates/kelva-drivers/src/bacnet.rs
  want accepted no_bacnet_stack_and_no_stated_commit --manifests
  # bacnet_stated <commit>...: a crate of the stack, and what the source states.
  bacnet_stated() {
    crate <<< "bacnet-client = { git = \"$bacnet\", rev = \"$other\" }"
    stated "$@"
  }
  bacnet_stated "$pin"
  want "states $pin as the BACnet stack's commit, and the manifests name $other" \
    another_stated_bacnet_commit --manifests
  bacnet_stated "$pin"
  want "states $pin as the BACnet stack's commit" another_stated_bacnet_commit_in_the_lint_part
  once="must state the BACnet stack's commit once, on a line of its own"
  bacnet_stated "$other" "$other"
  want "$once" a_bacnet_commit_stated_twice --manifests
  bacnet_stated "${other:0:12}"
  want "$once" a_short_stated_bacnet_commit --manifests
  bacnet_stated "$other"
  : > crates/kelva-drivers/src/bacnet.rs
  want "$once" a_bacnet_commit_that_is_not_stated --manifests
  bacnet_stated "$other"
  rm crates/kelva-drivers/src/bacnet.rs
  want "$once" a_bacnet_driver_that_is_missing --manifests
  # bacnet_hidden <line>: the right constant stands in a comment, and the compiler takes this line.
  bacnet_hidden() {
    bacnet_stated "$other"
    printf '/*\n%s\n*/\n%s\n' "$(cat crates/kelva-drivers/src/bacnet.rs)" "$1" > hidden
    mv hidden crates/kelva-drivers/src/bacnet.rs
  }
  bacnet_hidden "pub static STACK_COMMIT: &str = \"$pin\";"
  want "$once" a_bacnet_commit_in_a_comment_beside_another_in_a_static --manifests
  bacnet_hidden 'pub use settings::STACK_COMMIT;'
  want "$once" a_bacnet_commit_in_a_comment_beside_one_from_elsewhere --manifests
  bacnet_hidden "pub const  STACK_COMMIT: &str = \"$pin\";"
  want "$once" a_bacnet_commit_in_a_comment_beside_another_spelling --manifests
  # bacnet_resolved <source>: the same entry, and where cargo resolved the crate from.
  bacnet_resolved() {
    crate <<< "bacnet-client = { git = \"$bacnet\", rev = \"$other\" }"
    resolve "git+$engine?rev=$pin#$pin" "git+$library?rev=$commit#$commit" "$tmp/library" \
      "{\"name\": \"bacnet-npdu\", \"source\": \"$1\", \"manifest_path\": \"$tmp/bacnet/Cargo.toml\"}"
  }
  bacnet_resolved "git+$bacnet?rev=$other#$other"
  want accepted a_bacnet_crate_resolved_at_the_commit
  bacnet_resolved "git+$bacnet?rev=$pin#$pin"
  want 'cargo resolves bacnet-npdu from' a_bacnet_crate_resolved_at_another_commit
  bacnet_resolved 'registry+https://github.com/rust-lang/crates.io-index'
  want 'cargo resolves bacnet-npdu from' a_bacnet_crate_resolved_from_a_registry

  # A manifest that cannot be read is refused, and one git does not track yet is read (nothing in
  # these trees is tracked).
  crate <<< 'oce-bind = {'
  want 'cannot be read as TOML' a_manifest_that_is_not_toml --manifests

  # The full check runs in the Rust lane, so each file that can break the equality turns it on.
  cd "$(dirname "$self")"
  local path
  for path in ENGINE_PIN Cargo.toml Cargo.lock crates/kelva-runtime/Cargo.toml .cargo/config.toml \
    crates/kelva-drivers/src/bacnet.rs scripts/check-pins.sh .agents/gate.sh; do
    if [[ $(bash ci-lanes.sh --paths <<< "$path") != *rust=true* ]]; then
      echo "FAIL: check-pins: a change to $path skips the lane that compares the pins" >&2
      failed=1
    fi
  done
  [[ $failed == 0 ]] || exit 1
  echo 'Engine pin rules hold.'
  finished=yes
}

case "${1:-}:$#" in
  :0) check resolved ;;
  --manifests:1) check manifests ;;
  --self-test:1) self_test ;;
  *) echo 'usage: bash scripts/check-pins.sh [--manifests|--self-test]' >&2; exit 2 ;;
esac
