{
  description = "OpenTrueSign: PAdES and CAdES document signing";

  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.11";

  outputs = { nixpkgs, ... }:
    let
      forEachSystem = f: nixpkgs.lib.genAttrs [ "x86_64-linux" "aarch64-linux" ]
        (system: f nixpkgs.legacyPackages.${system});
    in
    {
      devShells = forEachSystem (pkgs: {
        default = pkgs.mkShell {
          packages = with pkgs; [
            cargo rustc clippy rustfmt rust-analyzer pkg-config
            gtk4 libadwaita poppler openssl
            # test tools: independent validators and a software smart card
            poppler-utils qpdf softhsm opensc
          ];
          OPENSSL_MODULES = "${pkgs.pkcs11-provider}/lib/ossl-modules";
          OPENTRUESIGN_DRIVERS = "${pkgs.opensc}/lib/opensc-pkcs11.so";
          SOFTHSM2_MODULE = "${pkgs.softhsm}/lib/softhsm/libsofthsm2.so";
          # GTK's own file chooser aborts the app without its settings schemas
          shellHook = ''
            export XDG_DATA_DIRS=${pkgs.gtk4}/share/gsettings-schemas/${pkgs.gtk4.name}:$XDG_DATA_DIRS
          '';
        };
      });
    };
}
