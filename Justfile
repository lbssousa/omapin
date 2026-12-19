set shell := ["bash", "-uc"]

dev_socket := env("XDG_RUNTIME_DIR", "/run/user/1000") / "omapin-dev.sock"
plugin_link := env("HOME") / ".config/omarchy/plugins/lbssousa.omapin"

default:
    @just --list

# Debug build.
build:
    cargo build

# Unit + integration tests, formatting and clippy.
test:
    cargo test --locked
    node --test tests/field-editor.test.mjs tests/pinentry-text.test.mjs
    cargo fmt --check
    cargo clippy --all-targets --locked -- -D warnings

# Protocol tests against the real QML plugin in a throwaway Quickshell
# instance (needs this Wayland session; dialogs flash on screen).
test-plugin:
    cargo test --locked --test plugin -- --ignored

# Fuzz one target (assuan_session, dialog_response, data_encoding) for
# `secs` seconds; needs `rustup toolchain install nightly` and
# `cargo install cargo-fuzz`. New inputs go to fuzz/corpus/, crashes to
# fuzz/artifacts/.
fuzz target="assuan_session" secs="60":
    mkdir -p fuzz/corpus/{{target}}
    cargo +nightly fuzz run {{target}} fuzz/corpus/{{target}} fuzz/seeds/{{target}} -- -max_total_time={{secs}} -max_len=8192

# Run the dialog in a separate Quickshell instance, listening on its own
# socket, so QML edits only need this restarted — not omarchy-shell. The
# instance's folder is built in a temporary directory from dev/shell.qml, the
# plugin's QML and the shell's Commons and Ui: plugins may not carry symlinks.
dev language="":
    #!/usr/bin/env bash
    set -eu
    dir=$(mktemp -d)
    trap 'rm -rf "$dir"' EXIT
    for f in *.qml *.js i18n; do ln -s "$PWD/$f" "$dir/$f"; done
    ln -s /usr/share/omarchy/shell/Commons /usr/share/omarchy/shell/Ui "$dir/"
    cp dev/shell.qml "$dir/shell.qml"
    if [ -n "{{language}}" ]; then
      export OMARCHY_LANGUAGE_FILE="$dir/language"
      echo "{{language}}" > "$OMARCHY_LANGUAGE_FILE"
    fi
    OMAPIN_SOCKET={{dev_socket}} quickshell -p "$dir"

# Ask for a PIN through the `just dev` instance and print the Assuan reply.
try mode="getpin": build
    #!/usr/bin/env bash
    set -eu
    key='SETDESC Please enter the passphrase to unlock the OpenPGP secret key:%0A"Alice Example <alice@example.org>"%0A255-bit EDDSA key, ID 0123456789ABCDEF,%0Acreated 2025-01-01.%0A\nSETPROMPT Passphrase:\n'
    case "{{mode}}" in
      getpin) cmds='SETDESC Please unlock the card%0A%0ANumber: 0006 12345678%0AHolder: Alice Example\nSETPROMPT PIN\nGETPIN\n' ;;
      retry) cmds='SETDESC Please unlock the card%0A%0ANumber: 0006 12345678%0AHolder: Alice Example\nSETPROMPT PIN\nSETERROR Bad PIN (2 tries left)\nGETPIN\n' ;;
      repeat) cmds='SETDESC Please enter a passphrase to protect the new key\nSETPROMPT Passphrase:\nSETREPEAT Repeat:\nSETREPEATERROR Passphrases don'"'"'t match\nGETPIN\n' ;;
      save) cmds="${key}OPTION allow-external-password-cache\nSETKEYINFO n/omapin-try\nGETPIN\n" ;;
      confirm) cmds='SETDESC An ssh process requested the use of key%0AED25519 SHA256:0123456789abcdef%0A(alice@laptop)%0ADo you want to allow this?\nSETOK Allow\nSETNOTOK Deny\nCONFIRM\n' ;;
      message) cmds='SETDESC Please enter your PIN at the reader'"'"'s pinpad\nMESSAGE\n' ;;
      *) echo "modes: getpin retry repeat save confirm message" >&2; exit 2 ;;
    esac
    printf '%b' "${cmds}BYE\n" | OMAPIN_SECRET_TOOL=/bin/true OMAPIN_SOCKET={{dev_socket}} target/debug/omapin

# Load this checkout's plugin in the real shell (restarts omarchy-shell: a
# keepLoaded service survives plugin hot-reloads).
link:
    ln -sfn "$PWD" {{plugin_link}}
    omarchy-shell shell rescanPlugins
    omarchy-shell shell enablePlugin lbssousa.omapin '{}'
    omarchy-restart-shell

# Build the Arch package into packaging/. --nodeps: cargo usually comes from
# rustup in ~/.cargo, which pacman doesn't know about.
pkg:
    cd packaging && makepkg -f --nodeps

# Build the Nix package (flake.nix) into ./result, running the tests too.
nix:
    nix build -L
