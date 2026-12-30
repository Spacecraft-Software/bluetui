#!/usr/bin/env python3
# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-or-later
"""Build the release files in dist/ and put their checksums in packaging/.

The source archive contains the committed files and every dependency, so that
packages build without a network. Beacon is left out, because it is paused.
packaging/ is left out too, because it holds the checksum of the archive. The
same commit and Cargo version always give the same bytes.

Needs git, cargo and cargo-cyclonedx.
"""

import datetime
import gzip
import hashlib
import io
import json
import os
import pathlib
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import tomllib

ROOT = pathlib.Path(__file__).resolve().parent.parent
DIST = ROOT / "dist"
LEFT_OUT = ["crates/beacon", "packaging", "assets", ".github"]
TARGETS = ["x86_64-unknown-linux-gnu", "aarch64-unknown-linux-gnu"]
NIX_ALPHABET = "0123456789abcdfghijklmnpqrsvwxyz"


def run(*command, cwd=ROOT, **options):
    return subprocess.run(command, cwd=cwd, check=True, stdout=subprocess.PIPE, **options).stdout


def replace(path, pattern, new):
    text, count = re.subn(pattern, lambda _: new, path.read_text(), flags=re.M)
    if count != 1:
        sys.exit(f"{path}: expected one match for {pattern}, found {count}")
    path.write_text(text)


def nix_base32(digest):
    number = int.from_bytes(digest, "little")
    return "".join(NIX_ALPHABET[number >> (5 * i) & 31] for i in reversed(range(52)))


def stub(crate):
    """Empty a crate that Linux never builds. Cargo still reads its manifest."""
    lines = []
    keep = True
    # `cargo vendor` writes every manifest in one form: a line that starts with
    # `[` opens a table, and the lines of a long value are indented.
    for line in (crate / "Cargo.toml").read_text().splitlines(keepends=True):
        if line.startswith("["):
            # Targets would point at files that are gone.
            keep = line.strip() not in ["[lib]", "[[bin]]", "[[test]]", "[[example]]", "[[bench]]"]
        if keep and not re.match(r"(auto\w+|build|links) = ", line):
            lines.append(line)
    checksum = json.loads((crate / ".cargo-checksum.json").read_text())
    shutil.rmtree(crate)
    (crate / "src").mkdir(parents=True)
    (crate / "src/lib.rs").write_text("")
    (crate / "Cargo.toml").write_text("".join(lines))
    checksum["files"] = {}
    (crate / ".cargo-checksum.json").write_text(json.dumps(checksum))


def vendor(stage):
    run("cargo", "vendor", "--locked", "--quiet", "--versioned-dirs", "vendor", cwd=stage)
    (stage / ".cargo").mkdir()
    (stage / ".cargo/config.toml").write_text(
        '[source.crates-io]\nreplace-with = "vendored-sources"\n\n'
        '[source.vendored-sources]\ndirectory = "vendor"\n'
    )
    built = set()
    for target in TARGETS:
        metadata = json.loads(
            run("cargo", "metadata", "--format-version=1", "--locked", "--offline",
                "--all-features", f"--filter-platform={target}", cwd=stage)
        )
        used = {node["id"] for node in metadata["resolve"]["nodes"]}
        built |= {f"{p['name']}-{p['version']}" for p in metadata["packages"] if p["id"] in used}
    for crate in (stage / "vendor").iterdir():
        if crate.name not in built:
            stub(crate)
    # Fails if the archive needs anything else. The empty Cargo home hides the
    # crates that this computer already has.
    with tempfile.TemporaryDirectory() as home:
        run("cargo", "metadata", "--format-version=1", "--locked", "--offline", cwd=stage,
            env={**os.environ, "CARGO_HOME": home})


def pack(stage, name, when):
    def clean(entry):
        entry.uid = entry.gid = 0
        entry.uname = entry.gname = ""
        entry.mtime = when
        entry.mode = 0o755 if entry.isdir() or entry.mode & 0o100 else 0o644
        return entry

    data = io.BytesIO()
    with gzip.GzipFile(fileobj=data, mode="wb", filename="", mtime=when) as zipped:
        with tarfile.open(fileobj=zipped, mode="w", format=tarfile.GNU_FORMAT) as archive:
            archive.add(stage, name, filter=clean)
    return data.getvalue()


def main():
    if run("git", "status", "--porcelain", "--", ".", ":!packaging"):
        sys.exit("commit your changes first: the archive is made from the last commit")
    version = tomllib.loads((ROOT / "Cargo.toml").read_text())["package"]["version"]
    heading = rf"^## {re.escape(version)} — (\d{{4}}-\d\d-\d\d)$"
    date = re.search(heading, (ROOT / "CHANGELOG.md").read_text(), flags=re.M)
    if not date:
        sys.exit(f"CHANGELOG.md has no heading `## {version} — YYYY-MM-DD`")
    midnight = datetime.datetime.fromisoformat(date[1]).replace(tzinfo=datetime.UTC)
    when = int(midnight.timestamp())
    name = f"bluetui-{version}"

    with tempfile.TemporaryDirectory(dir=ROOT / "target") as scratch:
        stage = pathlib.Path(scratch) / name
        stage.mkdir()
        run("tar", "x", "-C", str(stage), input=run("git", "archive", "HEAD"))
        for path in LEFT_OUT:
            shutil.rmtree(stage / path)
        replace(stage / "Cargo.toml", r', "crates/beacon"', "")
        # Drops what only Beacon needs from Cargo.lock; versions do not change.
        run("cargo", "metadata", "--format-version=1", "--offline", cwd=stage)
        run("cargo", "cyclonedx", "--quiet", "--format=json", "--all-features",
            f"--target={TARGETS[0]}", cwd=stage,
            env={**os.environ, "SOURCE_DATE_EPOCH": str(when)})
        # The names in the list must not reveal where it was made.
        sbom = (stage / "bluetui.cdx.json").read_text().replace(str(stage), f"/{name}")
        for extra in stage.rglob("*.cdx.json"):
            extra.unlink()
        vendor(stage)
        archive = pack(stage, name, when)

    shutil.rmtree(DIST, ignore_errors=True)
    DIST.mkdir()
    (DIST / f"{name}.tar.gz").write_bytes(archive)
    (DIST / f"{name}.cdx.json").write_text(sbom)
    sums = "".join(
        f"{hashlib.sha256(file.read_bytes()).hexdigest()}  {file.name}\n"
        for file in sorted(DIST.iterdir())
    )
    (DIST / "SHA256SUMS").write_text(sums)

    digest = hashlib.sha256(archive)
    packaging = ROOT / "packaging"
    replace(packaging / "PKGBUILD", r"^sha256sums=.*$", f"sha256sums=('{digest.hexdigest()}')")
    replace(packaging / "default.nix", r'sha256 = ".*"', f'sha256 = "{digest.hexdigest()}"')
    replace(packaging / "guix.scm", r'\(base32 ".*?"\)', f'(base32 "{nix_base32(digest.digest())}")')
    print(sums, end="")


if __name__ == "__main__":
    main()
