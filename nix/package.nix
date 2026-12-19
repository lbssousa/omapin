# Builds the same files as packaging/PKGBUILD: the binary in bin/ and the
# shell plugin in share/omapin/plugin. The version comes from Cargo.toml.
{
  lib,
  rustPlatform,
  pinentry-gnome3,
  pinentry-curses,
  libsecret,
}:
let
  cargoToml = (lib.importTOML ../Cargo.toml).package;
in
rustPlatform.buildRustPackage {
  pname = cargoToml.name;
  inherit (cargoToml) version;

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ../Cargo.toml
      ../Cargo.lock
      ../src
      ../tests
      ../manifest.json
      ../PinentryDialog.qml
      ../PinentryService.qml
      ../FieldEditor.js
      ../PinentryText.js
      ../i18n
    ];
  };

  cargoLock.lockFile = ../Cargo.lock;

  # The fallback pinentries and secret-tool are looked up at /usr/bin, which Nix doesn't
  # have.
  postPatch = ''
    substituteInPlace src/fallback.rs \
      --replace-fail /usr/bin/pinentry-gnome3 ${lib.getExe' pinentry-gnome3 "pinentry-gnome3"} \
      --replace-fail /usr/bin/pinentry-curses ${lib.getExe' pinentry-curses "pinentry-curses"}
    substituteInPlace src/keyring.rs \
      --replace-fail /usr/bin/secret-tool ${lib.getExe' libsecret "secret-tool"}
  '';

  postInstall = ''
    install -Dm644 -t $out/share/omapin/plugin manifest.json PinentryDialog.qml PinentryService.qml FieldEditor.js PinentryText.js
    cp -r i18n $out/share/omapin/plugin/
  '';

  meta = {
    description = cargoToml.description;
    homepage = "https://github.com/lbssousa/omapin";
    license = lib.licenses.mit;
    mainProgram = "omapin";
    platforms = lib.platforms.linux;
  };
}
