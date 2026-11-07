# Development shell for NixOS: `nix-shell`, then `cargo run`.
{ pkgs ? import <nixpkgs> { } }:
pkgs.mkShell {
  nativeBuildInputs = [ pkgs.pkg-config ];
  buildInputs = with pkgs; [
    libxcb
    libxkbcommon
    wayland
    vulkan-loader
    fontconfig
    freetype
    openssl
  ];
  LD_LIBRARY_PATH = pkgs.lib.makeLibraryPath (with pkgs; [
    wayland
    libxkbcommon
    vulkan-loader
  ]);
}
