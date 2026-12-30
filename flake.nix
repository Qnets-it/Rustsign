{
  description = "OpenTrueSign: PAdES and CAdES document signing";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs = { nixpkgs, ... }:
    let
      forEachSystem = f: nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ]
        (system: f nixpkgs.legacyPackages.${system});

      # Reads the compressed certificates on Bit4id cards, which released versions cannot.
      # Unmerged: go back to pkgs.opensc once a release has https://github.com/OpenSC/OpenSC/pull/4025
      openscBit4id = pkgs: pkgs.opensc.overrideAttrs (old: {
        version = "0.27.1-bit4id";
        src = pkgs.fetchFromGitHub {
          owner = "3v1n0";
          repo = "OpenSC";
          rev = "05d943d4e0169ca65bea2ad7b1cbdaf8a0e4b1a8";
          hash = "sha256-Q8V7JiKulshoCso0jzSIEByF10qZ1XT1W3eMEOayL5U=";
        };
        # Without nixpkgs' own patch, for CVE-2026-10275, which is already in this source.
        patches = [ ./packaging/opensc-old-idemia.patch ];
        enableParallelBuilding = true;
        env = (old.env or { }) // {
          PCSC_CFLAGS = "-I${pkgs.lib.getDev pkgs.pcsclite}/include/PCSC";
        };
      });

      # The card maker's closed driver, the only one that can use the key for legal signatures.
      # Downloaded from Bit4id by whoever runs this: do not ship it with the app.
      # The link always serves the latest version, so the hash needs updating when that changes.
      bit4id = pkgs: pkgs.stdenv.mkDerivation {
        pname = "bit4id-middleware";
        version = "1.4.11.836";
        src = pkgs.fetchurl {
          url = "https://cdn.bit4id.com/es/soporte/downloads/middleware/Bit4id_Middleware.zip";
          sha256 = "0f6d45d1f7d550f9188404feb23f977b8b19b4b7f5475eef8fc79647d9be9ff5";
        };
        nativeBuildInputs = with pkgs; [ unzip dpkg autoPatchelfHook ];
        buildInputs = [ pkgs.stdenv.cc.cc.lib ];
        appendRunpaths = [ "${pkgs.lib.getLib pkgs.pcsclite}/lib" ]; # opened by name at run time
        unpackPhase = ''
          unzip $src Bit4id_Middleware.deb
          dpkg-deb -x Bit4id_Middleware.deb .
        '';
        installPhase = ''
          mkdir -p $out/lib
          cp -r usr/lib/bit4id $out/lib/
        '';
        dontStrip = true;
      };
    in
    {
      devShells = forEachSystem (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo rustc clippy rustfmt rust-analyzer pkg-config
            gtk4 libadwaita poppler openssl
            # test tools: independent validators and a software smart card
            poppler-utils qpdf softhsm (openscBit4id pkgs)
          ];
          # libpcsclite is opened by name at run time
          NIX_LDFLAGS = "-rpath ${pkgs.lib.getLib pkgs.pcsclite}/lib";
          OPENSSL_MODULES = "${pkgs.pkcs11-provider}/lib/ossl-modules";
          OPENTRUESIGN_DRIVERS = pkgs.lib.optionalString pkgs.stdenv.hostPlatform.isx86_64
            "${bit4id pkgs}/lib/bit4id/libbit4xpki.so:" + "${openscBit4id pkgs}/lib/opensc-pkcs11.so";
          SOFTHSM2_MODULE = "${pkgs.softhsm}/lib/softhsm/libsofthsm2.so";
          # GTK's own file chooser aborts the app without its settings schemas
          shellHook = ''
            export XDG_DATA_DIRS=${pkgs.gtk4}/share/gsettings-schemas/${pkgs.gtk4.name}:$XDG_DATA_DIRS
          '';
        };
      });
    };
}
