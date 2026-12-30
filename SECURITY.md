# Security policy

## Reporting a problem

Email `Mohamed.Hammad@SpacecraftSoftware.org`. Please do not open a public issue.
Say which version you use, what happens, and how to repeat it.

You can expect an acknowledgment within 14 days. This is a hobby project, so a fix
may take longer.

## What is covered

- This fork, <https://github.com/Spacecraft-Software/bluetui>: the terminal interface,
  the command line, and `bluetui-core`.
- Pairing matters most: anything that accepts a pairing, or shows or sends a code,
  without the user's decision.
- Text from nearby devices that reaches the terminal unfiltered.

Not covered: BlueZ, the kernel, device firmware, and upstream
[pythops/bluetui](https://github.com/pythops/bluetui). Report those to their own
projects. Beacon is paused and unreleased.

## Supported versions

Only the latest version of the `spacecraft` branch gets fixes. Older versions get
none.

## Disclosure

Please keep a problem private until a fix is out, or for 90 days after your report,
whichever comes first. After that it is published even without a fix. Published
problems appear in the repository's security advisories and in
[`CHANGELOG.md`](CHANGELOG.md).

## Credit

Reporters are named in the advisory and in [`CREDITS.md`](CREDITS.md), unless they
prefer not to be.
