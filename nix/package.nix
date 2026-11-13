# A Nix package for zcel: `nix-build` at the repository root builds it
# (through default.nix), or `pkgs.callPackage ./nix/package.nix { }` from an
# overlay or a NixOS configuration. Installs bin/zcel, the desktop entry, the
# icons and the AppStream metadata. shell.nix is the development shell.
{
  lib,
  rustPlatform,
  pkg-config,
  makeWrapper,
  fontconfig,
  freetype,
  libxcb,
  libxkbcommon,
  openssl,
  vulkan-loader,
  wayland,
}:

let
  cargoToml = lib.importTOML ../Cargo.toml;
in
rustPlatform.buildRustPackage {
  pname = "zcel";
  inherit (cargoToml.workspace.package) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../crates
      ../assets
      ../tools/bundle/linux_share.sh
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;
  cargoBuildFlags = [ "-p" "zcel" ];

  nativeBuildInputs = [
    pkg-config
    makeWrapper
  ];
  buildInputs = [
    fontconfig
    freetype
    libxcb
    libxkbcommon
    openssl
    vulkan-loader
    wayland
  ];

  # The workspace tests run in CI; some need a display, which the build
  # sandbox does not have.
  doCheck = false;

  postInstall = ''
    sh tools/bundle/linux_share.sh $out
    # gpui loads these at run time rather than linking them.
    wrapProgram $out/bin/zcel \
      --prefix LD_LIBRARY_PATH : ${
        lib.makeLibraryPath [
          libxkbcommon
          vulkan-loader
          wayland
        ]
      }
  '';

  meta = {
    description = "Fast, native spreadsheet editor";
    homepage = "https://github.com/zcel-org/zcel";
    changelog = "https://github.com/zcel-org/zcel/blob/main/CHANGELOG.md";
    license = with lib.licenses; [
      mit
      asl20
    ];
    mainProgram = "zcel";
    platforms = lib.platforms.linux;
  };
}
