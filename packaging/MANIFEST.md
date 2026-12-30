<!--
SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
SPDX-License-Identifier: CC-BY-SA-4.0
-->

# Release manifest: bluetui 0.9.0

## Identity

- Based on upstream `pythops/bluetui` 0.8.3
- Release date: 2026-12-29, UTC
- Tag: `spacecraft-v0.9.0`, signed; the commit is the one the tag names
- Assurance category C (The Steelbore Standard v2.26)

## Files

| File | SHA-256 |
|------|---------|
| `bluetui-0.9.0.tar.gz`: source code and every dependency | `dbea9e9eff2fe4926b8ec25907ec80499262dae8c75575cab8e3cbb179841125` |
| `bluetui-0.9.0.cdx.json`: list of the software in it (CycloneDX SBOM) | `6c76c64959b38e5a696ccc3b1efd968b447f4dd88ce0ad5e43044cf0317e4367` |

`SHA256SUMS` holds the same values. The three package definitions check the first.

## How it was made

`./tools/release.py` with Cargo 1.96.0 (`rust-toolchain.toml`) and cargo-cyclonedx
0.5.10. Running it again on the tagged commit gives the same archive, byte for
byte. Whether the compiled program is also identical each time was not checked.

## Verification

- `./tools/check.sh`: 11 of 11 checks passed.
- Requirements BLU-SRS-001 to BLU-SRS-011 (`AGENTS.md`): 10 verified, 1 implemented
  (BLU-SRS-003, checked by reading the code), none withdrawn.
- Each package was built, tested, installed, run and removed on x86_64:

| Package | Environment | Rust | Tests | Result |
|---------|-------------|------|-------|--------|
| Arch Linux | New container | 1.101.0 | 145 passed | Runs; nothing left after removal |
| GNU Guix | Build sandbox, new profile | 1.93.0 | 145 passed | Runs; removed cleanly |
| Nix | Build sandbox, new profile | 1.99.1 | 145 passed | Runs; removed cleanly |

The packages were built from the archive above before it was published, so the
download address itself was not part of the test.

## Validation

- On the maintainer's computer with a real adapter: unpairing, listing, renaming
  a device and changing its name back.
- With a simulated Bluetooth service: pairing with a PIN code, a passkey, a code to
  compare and a code to type, in the interactive command line and as commands;
  trusting, connecting and switching the adapter off.

## Budgets

None are set (see "Compliance" in `Readme.md`).

## Known issues

- Not tested: aarch64, and pairing a real device through the command line.
- Nobody has listened to the line-by-line mode with a screen reader yet.
- A single command cannot answer a pairing that the other device starts. The
  full-screen interface and `--interactive` can.

## Conformance

The Steelbore Standard v2.26, Category C, tailored. `Readme.md` lists the
exceptions.
