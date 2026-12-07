{
  description = "vim-shell: An extensible Vim-keybind desktop shell for Hyprland";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";
  };

  outputs =
    {
      self,
      nixpkgs,
    }:
    let
      supportedSystems = [
        "x86_64-linux"
        "aarch64-linux"
      ];
      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
          vimShell = pkgs.rustPlatform.buildRustPackage {
            pname = "vim-shell";
            version = "0.1.0";

            src = pkgs.lib.cleanSource self;

            cargoLock = {
              lockFile = ./Cargo.lock;
            };

            nativeBuildInputs = with pkgs; [
              pkg-config
              wrapGAppsHook4
            ];

            buildInputs = with pkgs; [
              gtk4
              gtk4-layer-shell
              glib
              gdk-pixbuf
              pango
              cairo
              graphene
            ];

            meta = with pkgs.lib; {
              description = "Extensible Vim-keybind desktop shell and configurable top bar for Hyprland";
              license = licenses.mit;
              platforms = platforms.linux;
              mainProgram = "vim-shell";
            };
          };
        in
        {
          default = vimShell;
          vim-shell = vimShell;
        }
      );

      devShells = forAllSystems (
        system:
        let
          pkgs = nixpkgs.legacyPackages.${system};
        in
        {
          default = pkgs.mkShell {
            nativeBuildInputs = with pkgs; [
              cargo
              rustc
              rustfmt
              clippy
              rust-analyzer
              pkg-config
            ];

            buildInputs = with pkgs; [
              gtk4
              gtk4-layer-shell
              glib
              gdk-pixbuf
              pango
              cairo
              graphene
            ];

            RUST_SRC_PATH = "${pkgs.rust.packages.stable.rustPlatform.rustLibSrc}";
          };
        }
      );

      homeManagerModules = {
        default = import ./nix/hm-module.nix { inherit self; };
        vim-shell = import ./nix/hm-module.nix { inherit self; };
      };
    };
}
