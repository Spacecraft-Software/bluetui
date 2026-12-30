# SPDX-FileCopyrightText: 2026 Mohamed Hammad <Mohamed.Hammad@SpacecraftSoftware.org>
# SPDX-License-Identifier: GPL-3.0-only
#
# Nix package definition of a release (The Steelbore Standard §5.5):
#   nix-build -E 'with import <nixpkgs> {}; callPackage ./packaging/default.nix {}'
# To build the working tree instead, use the flake. `tools/release.py` sets sha256.
{
  lib,
  rustPlatform,
  fetchurl,
  dbus,
  pkg-config,
  texinfo,
}:
rustPlatform.buildRustPackage rec {
  pname = "bluetui";
  version = "0.9.1";

  src = fetchurl {
    url = "https://github.com/Spacecraft-Software/bluetui/releases/download/spacecraft-v${version}/bluetui-${version}.tar.gz";
    sha256 = "11d7d801e118de6dd5a56a4cb3d337489340cc7abead6a88116272b1d48d6c63";
  };
  # The archive contains every dependency.
  cargoVendorDir = "vendor";

  # A release build would turn off the overflow checks that the tests need.
  checkType = "debug";
  env.CARGO_PROFILE_DEV_DEBUG = "0"; # needs far less disk space

  buildInputs = [dbus];
  nativeBuildInputs = [pkg-config texinfo];

  postInstall = ''
    mkdir -p $out/share/info
    makeinfo --no-split --output=$out/share/info/bluetui.info doc/bluetui.texi
  '';

  meta = {
    description = "Manage Bluetooth on Linux from a full-screen interface, a command line or scripts";
    homepage = "https://github.com/Spacecraft-Software/bluetui";
    license = lib.licenses.gpl3Only;
    platforms = lib.platforms.linux;
    mainProgram = "bluetui";
  };
}
