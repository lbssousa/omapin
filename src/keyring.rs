//! Passphrases saved in the user's keyring, shared with the stock
//! pinentries: same schema, attributes and label as theirs.
//!
//! The keyring is whatever provides the Secret Service
//! (org.freedesktop.secrets): GNOME Keyring, oo7, KWallet's ksecretd. It is
//! reached through libsecret's `secret-tool`, which takes and gives the
//! passphrase over pipes, never as an argument.

use std::env;
use std::ffi::OsString;
use std::io::{self, Read, Write};
use std::process::{Child, Command, Stdio};

use zeroize::Zeroizing;

use crate::assuan::sanitize_display;

const SCHEMA: &str = "org.gnupg.Passphrase";
const STORED_BY: &str = "GnuPG Pinentry";

/// `secret-tool store` reads no more than 8 KiB, and cuts the rest.
pub const MAX_SECRET_BYTES: usize = 8 * 1024 - 1;
const MAX_STDERR_BYTES: u64 = 1024;

pub struct Keyring {
    program: Option<OsString>,
}

impl Keyring {
    pub fn from_env() -> Self {
        let program =
            env::var_os("OMAPIN_SECRET_TOOL").unwrap_or_else(|| "/usr/bin/secret-tool".into());
        Self {
            program: Some(program),
        }
    }

    /// A keyring that holds nothing and is never offered.
    pub fn disabled() -> Self {
        Self { program: None }
    }

    pub fn is_enabled(&self) -> bool {
        self.program.is_some()
    }

    /// The passphrase saved for this key. A keyring that fails is left alone
    /// for the rest of the session: the dialog asks instead.
    pub fn lookup(&mut self, keyinfo: &str) -> Option<Zeroizing<Vec<u8>>> {
        match self.try_lookup(keyinfo) {
            Ok(found) => found.filter(|secret| !secret.is_empty()),
            Err(e) => {
                self.fail("look up", &e);
                None
            }
        }
    }

    pub fn store(&mut self, keyinfo: &str, secret: &[u8]) {
        if let Err(e) = self.try_store(keyinfo, secret) {
            self.fail("save", &e);
        }
    }

    /// Removes the saved passphrase. False when there was none.
    pub fn clear(&mut self, keyinfo: &str) -> io::Result<bool> {
        let child = self
            .command("clear")?
            .args(["xdg:schema", SCHEMA, "keygrip", keyinfo])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()?;
        finish(child)
    }

    fn try_lookup(&self, keyinfo: &str) -> io::Result<Option<Zeroizing<Vec<u8>>>> {
        let mut child = self
            .command("lookup")?
            .args(["xdg:schema", SCHEMA, "keygrip", keyinfo])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .spawn()?;
        let secret = match child.stdout.take() {
            Some(mut out) => read_secret(&mut out),
            None => Err(io::Error::other("no output")),
        };
        // The pipe is closed by now, so a child still writing can't hang this.
        let found = finish(child)?;
        let secret = secret?;
        Ok(found.then_some(secret))
    }

    fn try_store(&self, keyinfo: &str, secret: &[u8]) -> io::Result<()> {
        if secret.len() > MAX_SECRET_BYTES {
            return Err(io::Error::other("passphrase too long"));
        }
        let mut child = self
            .command("store")?
            .arg(format!("--label=GnuPG: {keyinfo}"))
            .args(["--collection=default", "xdg:schema", SCHEMA])
            .args(["stored-by", STORED_BY, "keygrip", keyinfo])
            .stdin(Stdio::piped())
            .stdout(Stdio::null())
            .spawn()?;
        // Dropping the pipe right away ends the child's input.
        let written = match child.stdin.take() {
            Some(mut input) => input.write_all(secret),
            None => Err(io::Error::other("no input")),
        };
        if !finish(child)? {
            return Err(io::Error::other("secret-tool failed"));
        }
        written
    }

    fn command(&self, action: &str) -> io::Result<Command> {
        let program = self
            .program
            .as_ref()
            .ok_or_else(|| io::Error::other("the keyring is off"))?;
        let mut command = Command::new(program);
        command.arg(action).stderr(Stdio::piped());
        Ok(command)
    }

    fn fail(&mut self, what: &str, err: &io::Error) {
        eprintln!("omapin: couldn't {what} the passphrase in the keyring: {err}");
        self.program = None;
    }
}

/// Reads into a fixed, zeroized buffer: no reallocation, no stray copies.
fn read_secret(out: &mut impl Read) -> io::Result<Zeroizing<Vec<u8>>> {
    let mut buf = Zeroizing::new(vec![0u8; MAX_SECRET_BYTES + 1]);
    let mut len = 0;
    while len < buf.len() {
        match out.read(&mut buf[len..]) {
            Ok(0) => {
                buf.truncate(len);
                return Ok(buf);
            }
            Ok(n) => len += n,
            Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
            Err(e) => return Err(e),
        }
    }
    Err(io::Error::other("saved passphrase too long"))
}

/// Waits for secret-tool. It exits with 1 both when nothing matches and when
/// the keyring fails, but explains itself only in the second case.
fn finish(mut child: Child) -> io::Result<bool> {
    let mut complaint = Vec::new();
    if let Some(err) = child.stderr.take() {
        let _ = err.take(MAX_STDERR_BYTES).read_to_end(&mut complaint);
    }
    let status = child.wait()?;
    if status.success() {
        return Ok(true);
    }
    let complaint = sanitize_display(&String::from_utf8_lossy(&complaint));
    match complaint.lines().next() {
        None if status.code() == Some(1) => Ok(false),
        None => Err(io::Error::other(format!("secret-tool: {status}"))),
        Some(line) => Err(io::Error::other(line.to_string())),
    }
}
