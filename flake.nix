{
  description = "LogBrew CLI and MCP server for errors, logs, traces, metrics, OTLP, and analytics";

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
            description = "CLI and local MCP server for LogBrew errors, logs, traces, metrics, OTLP, and analytics";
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
