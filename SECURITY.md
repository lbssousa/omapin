# Security policy

## Supported versions

Only the latest release on `main` gets security fixes.

## Reporting a vulnerability

Please report vulnerabilities privately through GitHub's
[private vulnerability reporting](https://github.com/lbssousa/omapin/security/advisories/new),
not in a public issue. Include the version (`omapin`'s
`GETINFO version`, or `pacman -Q omapin`), what you did, and
what happened. You should get an answer within a week.

## Threat model

omapin asks for PINs and passphrases on behalf of gpg-agent.
The OpenPGP card's PIN (e.g. a Yubikey's) is the main asset. A PIN that
reaches the card corrupted also costs something: each wrong PIN uses up
one of a limited number of tries.

**In scope:**

- Leaking the PIN: to other users, to swap or core dumps, or through
  buffers that outlive the prompt.
- Corrupting the PIN between the dialog and gpg-agent (encoding, framing,
  version mismatches).
- Text from outside, such as a key's user ID in `SETDESC` (possibly
  through a forwarded agent), that disguises what the dialog shows or
  injects Assuan protocol lines.
- Denial of service against the pinentry binary by malformed input from
  the dialog.

**Out of scope, by design:**

- **Processes running as the same user.** They can already rewrite
  `gpg-agent.conf`, open this dialog themselves, or draw a look-alike
  layer-shell overlay. Same-uid is the trust boundary, as it is for
  gpg-agent itself. The socket only accepts peers with the user's uid.
- **The PIN inside omarchy-shell.** It passes through a QML `TextInput`
  and the JavaScript heap, which can't be wiped. The fields are cleared
  right after answering. This is the same exposure as the shell's polkit
  dialog.
- **Saved passphrases.** Saving is the user's choice, off by default. From
  then on the keyring protects the passphrase: any process of the same user
  can read it while the keyring is unlocked. `secret-tool` and the keyring
  don't lock their memory like omapin does, so a saved passphrase may reach
  swap.
- **A hung keyring.** gpg-agent waits while the keyring looks up or saves a
  passphrase, which may mean the user unlocking it.
- **A hung shell.** With no `SETTIMEOUT`, a shell that accepts the
  connection but never answers keeps the pinentry waiting. gpg-agent (or
  the user, with Ctrl-C) can still cancel it.
- **Memory pressure on the shell.** A same-uid client can send an endless
  request line to the plugin's socket.

## Hardening in place

- `mlockall`, non-dumpable process (no core dumps, no same-uid ptrace).
- Zeroized buffers for every copy of the PIN in the binary, and
  unbuffered writes to gpg-agent.
- Passphrases are saved only when gpg-agent allows it and the user asks, after
  gpg-agent is done with them. They reach `secret-tool` over pipes, never in
  arguments or logs, and it can't dump core.
- The PIN travels percent-encoded, so it's never JSON-unescaped into
  scratch memory. Protocol versioning makes mismatched halves fail closed.
- Display texts are stripped of control characters and bidirectional
  overrides, and rendered as plain text.
- Response lines to gpg-agent can't contain control characters.
- Bounded input: 1000-byte Assuan lines, 64 KiB dialog replies, and
  timeouts capped at one day.
- The Assuan session, the dialog-reply parser and the `D`-line encoder are
  fuzzed with cargo-fuzz (`fuzz/`): on every pull request that touches the
  code, and for longer every week.
- Releases are GPG-signed tags. Verify the signature
  (`git verify-tag vX.Y.Z`) before building.
