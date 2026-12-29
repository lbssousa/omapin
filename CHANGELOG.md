# Changelog

All notable changes to this project are documented here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions
follow [Semantic Versioning](https://semver.org/). Releases from 0.2.1 on
are GPG-signed tags (see the README's "Releases" section). Earlier versions
were never tagged.

## [Unreleased]

## [0.6.1] - 2026-12-27

### Security
- A shown passphrase no longer reaches the clipboard. Showing it switched the
  field to normal echo, where Ctrl+C copied what was selected, and a selection
  alone (Shift with the arrow keys, Ctrl+A) could go to Wayland's primary
  clipboard, which a middle click in another window pastes. The field now stays
  masked, which Qt never copies from, and the eye draws what's typed over it as
  plain text, which can't be selected; Ctrl+C is swallowed as well. Reported in
  the marketplace review of 0.6.0 (omacom/omarchy-plugin-marketplace#18969).

## [0.6.0] - 2026-12-19

### Changed
- Every dialog is laid out like the shell's polkit agent, as in omaskpass
  0.6.0. gpg-agent's description moves out of the card into the title pill:
  its first sentence heads, and its other lines (the key's user ID and ID, the
  card's number and holder) follow dimmer, under gpg-agent's error in red,
  which stays while the prompt is open. The card holds one row: a field (or
  two, for a new passphrase, with "Save in keyring" under them), gpg-agent's
  buttons for a confirmation, or an information glyph for a message. Cancel
  shows under a field's card once the pointer moves, and a message's OK under
  its card. Right-to-left languages mirror the dialog.
- The passphrase field can show what's typed, like the stock pinentries: an
  eye at its end (click it, or Tab to it and press Space) shows both fields
  in clear, for a program that calls the pinentry itself to ask for a
  one-time code, say. Every prompt starts hidden.
- Enter no longer confirms a confirmation by itself (a key's use by ssh, for
  example): Cancel has the focus, and OK takes a click, or Tab and Enter.
- The option to save a passphrase reads "Save in keyring", translated into the
  shell's language (50 languages), instead of gpg-agent's "Save in password
  manager". Only the plugin changed: the binary and the protocol are the same.

### Fixed
- The NixOS module's link service no longer loses a race with whoever changes
  `~/.config/omarchy/plugins/<id>` at the same moment. It doesn't make its
  link inside a folder that just appeared there, and it moves its link with an
  atomic swap, putting back what it finds if that isn't its link. Where `mv`
  or the file system can't swap (coreutils before 9.5, some network file
  systems), the link stays as it is. Found in the Omarchy plugin
  marketplace's review.

## [0.5.0] - 2026-12-13

### Added
- The dialog can save a key's passphrase in your keyring (GNOME Keyring, oo7,
  KWallet or any other Secret Service), and omapin then answers without
  asking. It's off until you turn it on in the prompt, and it uses the same
  entries as `pinentry-gnome3`: passphrases saved there now work here too,
  without a prompt. `no-allow-external-cache` in `gpg-agent.conf` turns it
  off. Needs both the new binary, which now depends on `libsecret`, and the
  new plugin; with only one of them updated, the option doesn't show.
- `CLEARPASSPHRASE` removes the saved passphrase, as gpg-agent asks when it
  turns out wrong.
- Tab and Shift+Tab move between the dialog's fields and the option.

### Fixed
- The theme's colours are read as `Commons.Color`, as Omarchy's own plugins
  do since Qt 6.12, whose own `Color` can hide the shell's. The dialog came up
  black in `just dev`.
- The NixOS module no longer replaces what is already at
  `~/.config/omarchy/plugins/<id>`. Its `L+` tmpfiles rule removed an
  existing checkout, with any local files or edits, to put its link there.
  A systemd user service now makes the link at login only where nothing is
  (never replacing what appears meanwhile), and moves only the link it made
  itself, recorded in `~/.local/state/omarchy-plugin-link/<id>`. A real
  folder or a link of your own, even one pinned to a package in the Nix
  store, stays. Found in the Omarchy plugin marketplace's review.
- Upgrading from the `L+` rule: its link isn't recorded, so the service
  leaves it until the package it points at is garbage-collected, then moves
  it. To switch at once, remove `~/.config/omarchy/plugins/<id>` and log in
  again (or run `systemctl --user start omarchy-plugin-link-<id>`).

## [0.4.3] - 2026-11-12

### Security
- The dialog's fields no longer let Qt read the clipboard. Qt 6.12.0 (what
  Arch ships) has every writable `TextInput` read the full clipboard text
  whenever the clipboard changes, without a paste, and a paste reads it
  synchronously too; both reads have no size cap, so another Wayland
  client offering oversized or endless text could stall the whole shell.
  The fields are now read-only, which turns off every clipboard path
  (automatic reads, the paste keys, middle click), and `FieldEditor.js`
  does the typing. Pasting into the dialog is no longer possible.
  Reported in the Omarchy plugin marketplace review (omacom/omarchy-plugin-marketplace#14649).

### Changed
- A read-only field gets no input method, so dead keys are composed by
  the field itself: a dead key and a letter make the accented letter, a
  dead key and Space (or the dead key twice) the accent alone, and ´ + c
  is ç in Portuguese locales. Input method scripts (CJK and others) remain
  unavailable, as in any password field.

## [0.4.2] - 2026-11-10

### Changed
- Set the dialog's Wayland layer namespace to `omarchy-polkit` so Hyprland
  applies background blur and darkening, matching the polkit agent dialog.

## [0.4.1] - 2026-10-28

### Changed
- The Arch package installs only the `omapin` binary, no longer a copy of
  the shell plugin in `/usr/share/omapin/plugin`: on Omarchy the plugin
  comes from the Omarchy plugin marketplace (`omarchy plugin add
  https://github.com/lbssousa/omapin.git`), as the install message and
  the README now say. Before upgrading, replace a link to the old copy
  with the marketplace's clone. The Nix package still ships the plugin
  for the flake's modules.

## [0.4.0] - 2026-10-27

### Changed
- The shell plugin moved from `plugin/` to the repository root
  (`manifest.json`, `PinentryService.qml`, `PinentryDialog.qml`), so the
  Omarchy plugin marketplace and `omarchy plugin add` can install it. The
  packages install the same files to the same place
  (`share/omapin/plugin`). The manifest gains `license`, `homepage`,
  `repository` and `keywords`, and `docs/dialog.png` becomes `preview.png`.
- `dev/` no longer carries symlinks, which plugins may not have: `just dev`
  and `just test-plugin` build their Quickshell folder in a temporary
  directory. `just link` links the checkout itself and rescans the shell's
  plugins.

### Added
- README sections on installing the plugin alone (`omarchy plugin add`)
  and on removing omapin.
- Flake modules for NixOS (`nixosModules.default`) and Home Manager
  (`homeModules.default`, also as `homeManagerModules`), both as
  `programs.omapin`. They install the package and do the README's
  per-user steps.

## [0.3.1] - 2026-10-20

### Added
- A Nix flake (`flake.nix`, `nix/package.nix`): `packages.<system>.default`,
  `overlays.default`, a dev shell and `nix flake check`. It installs the
  same files as the PKGBUILD (`just nix`).

## [0.3.0] - 2026-10-20

### Changed
- Renamed from pinentry-omarchy to omapin, along with the GitHub
  repository (`lbssousa/omapin`; the old URL redirects). Everything named
  after the project changes with it:
  - binary and package: `/usr/bin/omapin`, `omapin` (the package replaces
    `pinentry-omarchy`), plugin files under `/usr/share/omapin/plugin`;
  - socket: `$XDG_RUNTIME_DIR/omapin.sock`;
  - environment variables: `OMAPIN_SOCKET`, `OMAPIN_FALLBACK`;
  - shell plugin id: `lbssousa.omapin`;
  - Wayland layer namespace of the dialog: `omapin` (was
    `omarchy-pinentry`).

  To upgrade, remove the `~/.config/omarchy/plugins/lbssousa.pinentry`
  link, link and enable `lbssousa.omapin` and point `pinentry-program` in
  `~/.gnupg/gpg-agent.conf` at `/usr/bin/omapin` (see the README's
  "Install" section).

### Security
- The crate now forbids `unsafe` code (`#![forbid(unsafe_code)]`).

### Added
- A contribution guide (`CONTRIBUTING.md`), including the rule that every
  change comes with tests.
- This changelog.

## [0.2.1] - 2026-09-24

### Fixed
- `OK`/`ERR`/`S` response lines could exceed Assuan's 1000-byte line limit
  when the dialog returned a long error message. gpg-agent would then
  reject the line. They're now cut to fit at a character boundary. Found
  by fuzzing.

### Added
- cargo-fuzz targets for the Assuan session, the dialog-reply parser and
  the `D`-line encoder (`fuzz/`, `just fuzz`). They run on every pull
  request that touches the code, and for longer every week.
- A "Releases" section in the README: releases are GPG-signed tags.

### Changed
- The protocol code moved into a library (`src/lib.rs`, `src/session.rs`)
  so the fuzz targets can drive it. The binary's behavior is unchanged.

## 0.2.0 - 2026-09-24

### Security
Found in an internal review; none of these issues had been reported
externally.
- **The PIN lingered in memory that was never wiped.** It was left in a
  `BufReader`'s buffer when reading the dialog's reply, in the standard
  output buffer after the `D` line was written, in serde_json's scratch
  buffer when unescaping, and in temporary hex strings. Every copy now
  lives in a zeroized buffer, and responses are written to gpg-agent
  unbuffered.
- **Assuan injection:** an error message from the dialog was echoed into an
  `ERR` line without escaping, so a message containing newlines could
  inject `D`/`OK` lines into what gpg-agent read. Response lines are now
  free of control characters.
- **Display spoofing:** texts from gpg-agent (for example a key's user ID
  in `SETDESC`) could use control characters or bidirectional overrides to
  disguise what the dialog showed. They're now stripped.
- **Unbounded input:** `SETTIMEOUT` could overflow (in the binary and in the
  plugin's timer), and gpg-agent lines had no length limit. Timeouts are now
  capped at one day, and lines at Assuan's 1000 bytes.
- The fallback pinentries are now run by absolute path.

### Changed
- **Protocol v2** between the binary and the plugin: the PIN travels
  percent-encoded. The plugin refuses any other protocol version, so
  mismatched halves fail closed instead of sending the card a misread PIN.
  After upgrading, restart omarchy-shell.

### Added
- `SECURITY.md` (threat model, private vulnerability reporting).
- Much broader unit and integration tests, and protocol tests against the
  real QML plugin (`just test-plugin`).
- GitHub security tooling: CI, CodeQL, cargo-deny, OpenSSF Scorecard,
  Dependabot.

## 0.1.1 - 2026-09-24

### Fixed
- omarchy-shell logged a `PeerClosedError` warning for every prompt. The
  startup availability check now reuses its connection for the first
  prompt, and the plugin closes each connection itself after answering.

## 0.1.0 - 2026-09-24

### Added
- First release. The Rust pinentry speaks Assuan to gpg-agent, and the
  omarchy-shell plugin draws the prompt in the polkit agent's overlay
  dialog: `GETPIN` (with `SETREPEAT`), `CONFIRM`, `MESSAGE`. Without the
  shell it falls back to pinentry-gnome3 or pinentry-curses.
- Arch package (`packaging/PKGBUILD`).

[Unreleased]: https://github.com/lbssousa/omapin/compare/v0.6.1...HEAD
[0.6.1]: https://github.com/lbssousa/omapin/compare/v0.6.0...v0.6.1
[0.6.0]: https://github.com/lbssousa/omapin/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/lbssousa/omapin/compare/v0.4.3...v0.5.0
[0.4.3]: https://github.com/lbssousa/omapin/compare/v0.4.2...v0.4.3
[0.4.2]: https://github.com/lbssousa/omapin/compare/v0.4.1...v0.4.2
[0.4.1]: https://github.com/lbssousa/omapin/compare/v0.4.0...v0.4.1
[0.4.0]: https://github.com/lbssousa/omapin/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/lbssousa/omapin/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/lbssousa/omapin/compare/v0.2.1...v0.3.0
[0.2.1]: https://github.com/lbssousa/omapin/releases/tag/v0.2.1
