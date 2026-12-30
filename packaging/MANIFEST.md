<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# Release manifest: bluetui 0.9.1

## Identity

- Based on upstream `pythops/bluetui` 0.8.3
- Release date: 2026-12-30, UTC
- Tag: `spacecraft-v0.9.1`, signed; the commit is the one the tag names
- Assurance category C (The Steelbore Standard v2.26)

## Files

| File | SHA-256 |
|------|---------|
| `bluetui-0.9.1.tar.gz`: source code and every dependency | `11d7d801e118de6dd5a56a4cb3d337489340cc7abead6a88116272b1d48d6c63` |
| `bluetui-0.9.1.cdx.json`: list of the software in it (CycloneDX SBOM) | `a2c7d06cba0594e0be6cfa0a630a0c79632753766bb6a4cf7c5a4ecfe1553510` |

`SHA256SUMS` holds the same values. The three package definitions check the first.

## How it was made

`./tools/release.py` with Cargo 1.96.0 (`rust-toolchain.toml`) and cargo-cyclonedx
0.5.10. Running it again on the tagged commit gives the same archive, byte for
byte. Whether the compiled program is also identical each time was not checked.

## Verification

- `./tools/check.sh`: 11 of 11 checks passed.
- Requirements BLU-SRS-001 to BLU-SRS-012 (`AGENTS.md`): 11 verified, 1 implemented
  (BLU-SRS-003, checked by reading the code), none withdrawn.
- Each package was built, tested, installed, run and removed on x86_64:

| Package | Environment | Rust | Tests | Result |
|---------|-------------|------|-------|--------|
| Arch Linux | New container | 1.101.0 | 152 passed | Runs; nothing left after removal |
| GNU Guix | Build sandbox, new profile | 1.93.0 | 151 passed | Runs; removed cleanly |
| Nix | Build sandbox, new profile | 1.99.1 | 151 passed | Runs; removed cleanly |

The Arch build also runs the one test of `bluetui-core`.

The packages were built from the archive above before it was published, so the
download address itself was not part of the test.

## Validation

- Ending the full-screen interface with a signal, in a simulated terminal: the
  terminal is restored.
- For 0.9.0, not repeated because that code did not change:
  - On the maintainer's computer with a real adapter: unpairing, listing, renaming
    a device and changing its name back.
  - With a simulated Bluetooth service: pairing with a PIN code, a passkey, a code to
    compare and a code to type, in the interactive command line and as commands;
    trusting, connecting and switching the adapter off.

## Budgets

None are set (see "Compliance" in `Readme.md`).

## Known issues

- Not tested: aarch64, a crash of the full-screen interface, and pairing a real
  device through the command line.
- Nobody has listened to the line-by-line mode with a screen reader yet.
- A single command cannot answer a pairing that the other device starts. The
  full-screen interface and `--interactive` can.

## Conformance

The Steelbore Standard v2.26, Category C, tailored. `Readme.md` lists the
exceptions.
