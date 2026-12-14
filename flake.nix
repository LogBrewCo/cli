{
  description = "LogBrew CLI for error tracking, logs, traces, metrics, local OTLP collection, and MCP";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
  };

  outputs =
    { self, nixpkgs }:
    let
      supportedSystems = [
        "x86_64-linux"
        "aarch64-linux"
        "aarch64-darwin"
      ];
      forAllSystems = nixpkgs.lib.genAttrs supportedSystems;
      cargoToml = builtins.fromTOML (builtins.readFile ./Cargo.toml);
      version = cargoToml.package.version;

      mkPackage =
        pkgs:
        let
          inherit (pkgs) lib;
        in
        pkgs.rustPlatform.buildRustPackage {
          pname = "logbrew";
          inherit version;

          src = lib.fileset.toSource {
            root = ./.;
            fileset = lib.fileset.unions [
              ./Cargo.toml
              ./Cargo.lock
              ./LICENSE
              ./README.md
              ./src
              ./tests
            ];
          };

          cargoLock.lockFile = ./Cargo.lock;

          nativeBuildInputs = [
            pkgs.pkg-config
          ];

          buildInputs = [
            pkgs.aws-lc
          ];

          doCheck = false;

          nativeInstallCheckInputs = [ pkgs.versionCheckHook ];
          versionCheckProgramArg = "--version";
          doInstallCheck = true;

          meta = {
            description = "Command-line interface for LogBrew error tracking, logs, traces, metrics, and MCP";
            homepage = "https://logbrew.co";
            changelog = "https://github.com/LogBrewCo/cli/releases/tag/v${version}";
            license = lib.licenses.mit;
            mainProgram = "logbrew";
            platforms = supportedSystems;
          };
        };
    in
    {
      packages = forAllSystems (
        system:
        let
          pkgs = import nixpkgs { inherit system; };
          logbrew = mkPackage pkgs;
        in
        {
          default = logbrew;
          inherit logbrew;
        }
      );

      apps = forAllSystems (
        system:
        let
          logbrew = self.packages.${system}.logbrew;
        in
        {
          default = {
            type = "app";
            program = nixpkgs.lib.getExe logbrew;
            meta = logbrew.meta;
          };
        }
      );

      devShells = forAllSystems (
        system:
        let
          pkgs = import nixpkgs { inherit system; };
        in
        {
          default = pkgs.mkShell {
            inputsFrom = [ self.packages.${system}.logbrew ];
            packages = [
              pkgs.cargo
              pkgs.clippy
              pkgs.rustc
              pkgs.rustfmt
            ];
          };
        }
      );
    };
}
