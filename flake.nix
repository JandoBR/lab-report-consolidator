{
  description = "Consucaribe: app de escritorio (Tauri + Rust)";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    fenix = {
      url = "github:nix-community/fenix";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, fenix }:
    let
      system = "x86_64-linux";
      lib = nixpkgs.lib;
      pkgs = import nixpkgs { inherit system; };

      # Fuente única de la versión.
      version = (lib.importTOML ./src-tauri/Cargo.toml).package.version;

      # Dependencias nativas de webkit/gtk que consume Tauri en Linux.
      tauriRuntimeDeps = with pkgs; [
        webkitgtk_4_1
        librsvg
        gtk3
        glib
        glib-networking
        libsoup_3
        openssl
        gsettings-desktop-schemas
      ];

      # Cross de Windows (estándar de nixpkgs: los drv coinciden con la caché y
      # no hay que forzar ningún paquete "unsupported").
      mingw = pkgs.pkgsCross.mingwW64;

      # Rust con el target de Windows (gnu) para cross-compilar desde Linux.
      rustWindows = fenix.packages.${system}.combine [
        fenix.packages.${system}.stable.rustc
        fenix.packages.${system}.stable.cargo
        fenix.packages.${system}.targets.x86_64-pc-windows-gnu.stable.rust-std
      ];

      # El frontend se compila aparte y su `dist` se inyecta en el build de
      # Rust, porque tauri incrusta los assets al compilar.
      frontend = pkgs.buildNpmPackage {
        pname = "consucaribe-frontend";
        inherit version;
        src = ./frontend;
        npmDepsHash = "sha256-GoFzr4hl72Uny52vcVCTFz1pUWUHBviSjwXHySTf2lc=";
        npmInstallFlags = [ "--include=dev" ];
        npmBuildScript = "build";
        installPhase = ''
          runHook preInstall
          mkdir -p $out/dist
          cp -r dist/. $out/dist/
          runHook postInstall
        '';
      };

      consucaribe = pkgs.rustPlatform.buildRustPackage {
        pname = "consucaribe";
        inherit version;
        src = ./.;
        cargoLock.lockFile = ./Cargo.lock;
        cargoBuildFlags = [ "-p" "consucaribe" ];
        nativeBuildInputs = [ pkgs.pkg-config pkgs.wrapGAppsHook3 ];
        buildInputs = tauriRuntimeDeps;
        # tauri-build lee `frontendDist`: hay que colocarlo antes de compilar.
        preBuild = ''
          mkdir -p frontend/dist
          cp -r ${frontend}/dist/. frontend/dist/
        '';
        doCheck = false;
        meta = {
          description = "Extrae y consolida tablas de informes PDF";
          mainProgram = "consucaribe";
          platforms = lib.platforms.linux;
        };
      };

      windowsShell = pkgs.mkShell {
        packages = [
          pkgs.nodejs_22
          rustWindows
          mingw.stdenv.cc
          pkgs.pkg-config
          pkgs.binutils
          pkgs.nsis
        ];
        # El mingw de nixpkgs usa mcfgthread, así que no trae `libpthread.a`
        # que Rust (windows-gnu) pide al enlazar. Añadimos winpthreads al path.
        NIX_LDFLAGS = "-L${mingw.windows.pthreads}/lib";
      };
    in
    {
      packages.${system} = {
        default = consucaribe;
        inherit consucaribe frontend;
      };

      devShells.${system} = {
        default = pkgs.mkShell {
          packages = with pkgs; [
            uv
            nodejs_22
            rustc
            cargo
            rustfmt
            clippy
            binutils
            patchelf
            pkg-config
          ];
          buildInputs = tauriRuntimeDeps;
          shellHook = ''
            export XDG_DATA_DIRS="${pkgs.gtk3}/share:''${XDG_DATA_DIRS:-}"
          '';
        };

        # Entorno para cross-compilar el .exe de Windows.
        windows = windowsShell;

        # Compatibilidad con el nombre anterior.
        ci = windowsShell;
      };
    };
}
