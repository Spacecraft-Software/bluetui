#!/bin/sh
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Runs every check of this repository: `./tools/check.sh`. A check that cannot run,
# for example because its tool is missing, counts as a failure.
#
# Beacon is paused and needs graphics libraries, so it is left out. Build it in
# `nix develop` with `cargo clippy -p beacon`.

set -u
cd "$(dirname "$0")/.." || exit 1

logs=$(mktemp -d) || exit 1
trap 'rm -rf "$logs"' EXIT
trap 'exit 1' HUP INT TERM

formatting() { cargo fmt --all -- --check; }

clippy() {
    cargo clippy --locked --workspace --exclude beacon --all-targets --all-features -- -D warnings
}

tests() { cargo test --locked --workspace --exclude beacon; }

advisories() { cargo audit; }

dependencies() { cargo deny --all-features check; }

licenses() { reuse lint; }

manual() { makeinfo --no-split --error-limit=0 --output="$logs/bluetui.info" doc/bluetui.texi; }

# Standard §6.5: stored with LF, ending with a newline.
text_files() {
    bad=$(git ls-files --eol | grep -E '^i/(crlf|mixed)')
    # `git grep -I` skips binary files. The logos are upstream's own files.
    bad="$bad$(git grep -Il '' -- ':!assets' | while IFS= read -r file; do
        if [ -f "$file" ] && [ ! -L "$file" ] && [ -n "$(tail -c 1 "$file")" ]; then
            echo "no final newline: $file"
        fi
    done)"
    [ -z "$bad" ] || { echo "$bad"; return 1; }
}

# Standard §11.1: colors come from the theme.
colors() {
    pattern='Color::(Green|Yellow|Red|Blue|White|DarkGray)|\.(green|yellow|red|blue|white|on_dark_gray)\('
    ! git grep -nE "$pattern" -- src ':!src/theme.rs'
}

# Standard §5.7: AGENTS.md is the only agent context file.
context_files() {
    ! git ls-files | grep -E '(^|/)(CLAUDE(\.local)?\.md|AGENT\.md|GEMINI\.md|\.cursorrules)$'
}

# The other packages read the version from Cargo.toml.
versions() {
    version=$(sed -n 's/^version = "\(.*\)"$/\1/p' Cargo.toml | head -n 1)
    [ -n "$version" ] || return 1
    status=0
    grep -qF "@set VERSION $version" doc/bluetui.texi || { echo "doc/bluetui.texi"; status=1; }
    grep -qF "(version \"$version\")" packaging/guix.scm || { echo "packaging/guix.scm"; status=1; }
    grep -qx "pkgver=$version" packaging/PKGBUILD || { echo "packaging/PKGBUILD"; status=1; }
    grep -qF "version = \"$version\";" packaging/default.nix || { echo "packaging/default.nix"; status=1; }
    grep -qx "version = \"$version\"" crates/bluetui-core/Cargo.toml || { echo "bluetui-core"; status=1; }
    [ "$status" -eq 0 ] || echo "the files above do not have version $version"
    return "$status"
}

run() { "$1" >"$logs/$1" 2>&1; echo "$?" >"$logs/$1.status"; }

# Compiling twice at once would only make both wait for the same lock.
quick="formatting advisories dependencies licenses manual text_files colors context_files versions"
for check in $quick; do run "$check" & done
for check in clippy tests; do run "$check"; done
wait

failed=0
for check in $quick clippy tests; do
    if [ "$(cat "$logs/$check.status" 2>/dev/null)" = 0 ]; then
        echo "[OK] $check"
    else
        failed=1
        echo "[ERROR] $check"
        cat "$logs/$check"
    fi
done
exit "$failed"
