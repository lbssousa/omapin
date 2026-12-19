# omapin

[![ci](https://github.com/lbssousa/omapin/actions/workflows/ci.yml/badge.svg)](https://github.com/lbssousa/omapin/actions/workflows/ci.yml)
[![OpenSSF Scorecard](https://api.scorecard.dev/projects/github.com/lbssousa/omapin/badge)](https://scorecard.dev/viewer/?uri=github.com/lbssousa/omapin)

A GnuPG [pinentry](https://www.gnupg.org/related_software/pinentry/) for
[Omarchy](https://omarchy.org/) that asks for PINs and passphrases in the
same overlay dialog as the shell's polkit agent: same layer, scrim, card,
fonts, `[polkit]` theme colours and failure shake, following theme changes
live.

omapin was called **pinentry-omarchy** until 0.2.1. The binary, package,
socket, environment variables (`PINENTRY_OMARCHY_*` → `OMAPIN_*`) and
shell plugin (`lbssousa.pinentry` → `lbssousa.omapin`) were renamed with
it; see [CHANGELOG.md](CHANGELOG.md) for upgrading.

![A GnuPG PIN prompt drawn as a full-screen overlay dialog, in the Tokyo Night theme](preview.png)

## How it works

```
gpg-agent ──Assuan (stdin/stdout)──▶ omapin (Rust)
                                        │ one NDJSON line each way
                                        ▼
            $XDG_RUNTIME_DIR/omapin.sock
                                        │
                  plugin lbssousa.omapin (service) inside omarchy-shell
                                        │
                                  overlay dialog
```

- **`omapin`** (`src/`) speaks the pinentry Assuan protocol to
  gpg-agent: `GETPIN` (with `SETREPEAT`), `CONFIRM` (incl.
  `--one-button`), `MESSAGE`, the `SET*` texts and labels, `SETTIMEOUT`,
  `GETINFO`, and saved passphrases (see
  [Saved passphrases](#saved-passphrases)). For each prompt it sends the request over a connection to
  the plugin's socket (checking that the peer runs as the same user) and
  relays the answer. The connection opened at startup to check that the
  plugin is up carries the first prompt; the plugin closes each connection
  after answering.
- **The plugin** (`manifest.json` and the QML and JavaScript files at
  the repository root) is a third-party Omarchy shell plugin of kind
  `service`. It reuses the shell's own `qs.Commons` (`Color`, `Style`,
  `Border`) and `qs.Ui` (`BorderSurface`, `Button`) instead of copying
  styles. One request is served at a time; a second one gets `busy`. A
  client that disconnects (gpg-agent killing the pinentry, for example)
  closes its dialog.
- **The dialog** is laid out like the polkit agent's. gpg-agent's
  description goes in a title pill over the card: its first sentence heads,
  and its other lines (the key's user ID and ID, the card's number and
  holder) follow dimmer, under gpg-agent's error in red (a wrong PIN and the
  tries left) when there is one. These texts come from gpg-agent in your
  language and are shown as they are. The card holds one row:
  - a field (with a second one when gpg-agent asks for the passphrase
    twice, and "Save in keyring" under them when it can be saved), with
    Cancel under the card once the pointer moves. An eye at the field's end
    shows what's typed (click it, or Tab to it and press Space): the
    protocol never says whether a prompt asks for a secret, and a program
    that calls the pinentry itself may ask for a one-time code. Every
    prompt starts hidden;
  - for a confirmation, gpg-agent's buttons. Cancel has the focus, so
    Enter never confirms by itself: click OK, or Tab to it;
  - for a message, an information glyph, with OK under it.
- **Fallback:** if there's no Wayland session or the plugin isn't
  listening when the pinentry starts, it `exec`s `pinentry-gnome3` (or
  `pinentry-curses` without a display) with the same arguments, before
  saying anything to gpg-agent. `OMAPIN_FALLBACK` picks another
  program. If the shell goes away in the middle of a session, the pending
  prompt counts as cancelled.

### Saved passphrases

The dialog can save a key's passphrase in your keyring, and omapin then
answers gpg-agent without asking. The option is off for every prompt until
you turn it on (click it, or Tab and Space). The option reads "Save in
keyring", in the shell's language, whatever gpg-agent calls it.

- **Keyrings:** anything that provides the Secret Service
  (`org.freedesktop.secrets`): GNOME Keyring, oo7, KWallet. omapin reaches it
  through libsecret's `secret-tool`; `OMAPIN_SECRET_TOOL` picks another
  program. Without a keyring, the dialog asks as usual.
- **Shared with the stock pinentries:** entries are the same as
  `pinentry-gnome3`'s, so each uses what the other saved.
- **Wrong passphrases:** gpg-agent checks a key's passphrase before omapin
  saves it. The exception is the last of its three tries: a wrong one can be
  saved, makes the next operation fail once, and gpg-agent then deletes it.
- **Smartcard PINs** are never saved: gpg-agent doesn't allow it.
- **Forget one:** `secret-tool clear xdg:schema org.gnupg.Passphrase keygrip
  n/<keygrip>` (`gpg -K --with-keygrip` lists keygrips), or delete its
  "GnuPG: n/…" entry in your keyring's app. gpg-agent keeps its own copy for
  a while: `gpgconf --reload gpg-agent` drops it.
- **Turn it off:** add `no-allow-external-cache` to
  `~/.gnupg/gpg-agent.conf` and run `gpgconf --reload gpg-agent`. Do this if
  your KWallet wallet is encrypted with GPG: opening the wallet would need the
  passphrase that is looked up in it.

### Protocol between the two halves (v2)

Request: `{"v":2,"type":"getpin"|"confirm"|"message","title","desc","prompt","error","ok","cancel","notok","repeat","repeatError","timeout","save"}`
(empty fields are omitted; `repeat` is the second field's placeholder;
`timeout` is in seconds, at most 86400; `save`, when present, offers to save
the passphrase. The plugin uses its own label for that option and ignores
the text).

Response: `{"result":"ok"|"cancel"|"notok"|"timeout"|"busy"|"error","pin"?,"message"?,"save"?}`.
`save` is `true` when the user turned that option on.
`pin` is the UTF-8 PIN, percent-encoded (`encodeURIComponent`). The binary
therefore parses it without any JSON unescaping, which would leave
unwiped copies. The plugin refuses requests from any other protocol
version, so a binary and a plugin from different releases can never pass
a PIN the other misreads. A misread PIN would still be sent to the card
and use up a try.

### Security notes

See [SECURITY.md](SECURITY.md) for the threat model and how to report a
vulnerability. In short:

- **Memory:** the binary locks its memory (`mlockall`) and turns off core
  dumps and ptrace (non-dumpable). Every copy of the PIN it makes lives in
  a zeroized buffer: the socket read buffer, the decoded PIN and the
  encoded `D` lines. It writes to gpg-agent unbuffered, so no stdio buffer
  keeps the PIN.
- **Saved passphrases:** only when you ask. They go to `secret-tool` over
  pipes, never as arguments. Once saved, any program running as you can read
  them while the keyring is unlocked.
- **Socket:** it lives in the user's 0700 runtime directory, and the
  binary checks that the listening peer runs as the same user.
- **Displayed text:** texts from gpg-agent are stripped of control
  characters and bidirectional overrides (so a key's user ID can't
  disguise what is shown), and they are rendered as plain text, never
  rich text.
- **Assuan output:** responses to gpg-agent never carry raw control
  characters, so nothing the dialog says can inject protocol lines.
- **Inside omarchy-shell:** the PIN goes through a QML `TextInput` and the
  JavaScript heap, which can't be wiped. The fields are cleared as soon as
  the answer is sent. This is the same trade-off as the polkit dialog.

## Install

The pinentry needs both halves: the `omapin` binary, which gpg-agent runs,
and the shell plugin. The Arch package installs only the binary
(`bin/omapin`): on Omarchy the plugin comes from the Omarchy plugin
marketplace (see [The plugin](#the-plugin)). The Nix package installs
both, the plugin in `share/omapin/plugin`, which the flake's modules link.
Install one of them, then do the per-user steps.

### Arch/Omarchy (PKGBUILD)

```sh
just pkg                                  # packaging/omapin-*.pkg.tar.zst
sudo pacman -U packaging/omapin-*.pkg.tar.zst
```

The prefix is `/usr`. The package replaces `pinentry-omarchy`.

### Nix (flake)

```sh
nix profile add github:lbssousa/omapin
```

The prefix is `~/.nix-profile`. In a flake, use `packages.<system>.default`
or the `overlays.default` overlay (`pkgs.omapin`). The fallback
pinentries come from nixpkgs (`pinentry-gnome3`, `pinentry-curses`).

The flake also has modules that do the per-user steps below, both as
`programs.omapin`:

- `homeModules.default` (Home Manager, also standalone on Omarchy):
  installs the package, links the plugin into
  `~/.config/omarchy/plugins/`, points
  `services.gpg-agent.pinentry.package` at it (with
  `services.gpg-agent.enable`), and enables the plugin in the running
  shell on activation (`programs.omapin.enablePlugin`).
- `nixosModules.default`: installs the package, points
  `programs.gnupg.agent.pinentryPackage` at it (with
  `programs.gnupg.agent.enable`), and links the plugin for every user (a
  systemd user service, at every login, that only ever moves the link it
  made itself; a folder of your own there, or a link of your own, stays
  as it is). Enable the plugin in the shell yourself, or with the Home
  Manager module.

```nix
{
  inputs.omapin.url = "github:lbssousa/omapin";
  # Home Manager:
  #   imports = [ inputs.omapin.homeModules.default ];
  #   programs.omapin.enable = true;
}
```

### Per user

With `prefix` set to `/usr` or `$HOME/.nix-profile`:

```sh
omarchy plugin add https://github.com/lbssousa/omapin.git --enable   # the plugin, see below
echo "pinentry-program $prefix/bin/omapin" >> ~/.gnupg/gpg-agent.conf
gpgconf --reload gpg-agent
```

### The plugin

The repository root is also the plugin, so the Omarchy plugin marketplace
and `omarchy plugin add` can install it:

```sh
omarchy plugin add https://github.com/lbssousa/omapin.git --enable
```

That installs only the dialog: it still needs the `omapin` binary from one
of the packages above, and the `pinentry-program` line. With the Nix
package, link its `share/omapin/plugin` there instead (the flake's modules
do), not both. Update with `omarchy plugin update lbssousa.omapin`.

## Remove

Undo the per-user steps, then remove the package:

```sh
sed -i '\|^pinentry-program .*/omapin$|d' ~/.gnupg/gpg-agent.conf
gpgconf --reload gpg-agent
omarchy plugin remove lbssousa.omapin   # deletes the cloned plugin, or unlinks the Nix one
sudo pacman -R omapin                    # or: nix profile remove omapin
```

With the flake modules, set `programs.omapin.enable = false` and switch
instead. gpg-agent goes back to its default pinentry.

## Releases

`main` only takes squash-merged pull requests, which GitHub signs with its
own key. A release is therefore a **GPG-signed tag** made by the
maintainer on the merged commit. That tag, not `main`, is what should be
deployed: check it out and verify it against the maintainer's key
(`git verify-tag vX.Y.Z`) before building.

1. Open a PR that bumps the version in `Cargo.toml` (then run
   `cargo update -w`), `packaging/PKGBUILD` and `manifest.json`.
   The same PR turns the "Unreleased" section of
   [CHANGELOG.md](CHANGELOG.md) into the new version's release notes.
   Merge it.
2. Tag the merge commit and push the tag:
   ```sh
   git switch main && git pull
   git tag -s vX.Y.Z -m "omapin X.Y.Z"
   git push origin vX.Y.Z
   ```

## Development

| Recipe | What it does |
|---|---|
| `just test` | Unit tests, integration tests against a fake dialog, the fields' typing (`FieldEditor.js`) and the title pill's lines (`PinentryText.js`), with Node, `cargo fmt --check` and clippy |
| `just test-plugin` | Protocol tests against the real QML plugin in a throwaway Quickshell instance (needs the Wayland session; dialogs flash on screen) |
| `just fuzz [target] [secs]` | Fuzzes the Assuan session, the dialog-reply parser or the `D`-line encoder with cargo-fuzz (needs nightly Rust and `cargo install cargo-fuzz`) |
| `just dev [language]` | Runs the dialog in a separate Quickshell instance on its own socket (from `dev/shell.qml`, built in a temporary folder that links the plugin's QML and the shell's `Commons`/`Ui`; the checkout carries no symlinks, which plugins may not have; `just dev ar` shows it in Arabic, for example) |
| `just try [mode]` | Sends a sample request through the `just dev` instance: `getpin` (a card's PIN), `retry`, `repeat`, `save` (a key's passphrase), `confirm` or `message` |
| `just link` | Loads this checkout's plugin in the real shell (restarts omarchy-shell) |
| `just pkg` | Builds the Arch package |
| `just nix` | Builds the Nix package into `./result` (runs the tests too) |

omarchy-shell doesn't reload a `keepLoaded` service when its files change,
and its file watcher doesn't follow the plugin symlink. Iterate with
`just dev`, and restart the shell when you're done.

## Feedback and contributing

- **Bugs and feature requests:** [GitHub issues](https://github.com/lbssousa/omapin/issues).
- **Security vulnerabilities:** report them privately, as described in
  [SECURITY.md](SECURITY.md).
- **Contributions:** pull requests are welcome. See
  [CONTRIBUTING.md](CONTRIBUTING.md) for the rules: tests with every change,
  signed commits, and CI passing.
- **Release notes:** [CHANGELOG.md](CHANGELOG.md).

## License

[MIT](LICENSE).
