//! The Assuan conversation with gpg-agent: reads commands, asks the dialog,
//! and answers.

use std::io::{self, BufRead, Write};
use std::process;

use zeroize::Zeroizing;

use crate::assuan::{
    ERR_CANCELED, ERR_GENERAL, ERR_INV_VALUE, ERR_LINE_TOO_LONG, ERR_NOT_CONFIRMED, ERR_PIN_ENTRY,
    ERR_TIMEOUT, ERR_UNKNOWN_CMD, LineRead, MAX_LINE, Writer, read_line_limited, split_command,
};
use crate::keyring::Keyring;
use crate::request::{Kind, State, parse_keyinfo};
use crate::shell::Dialog;

/// What a session knows about the keyring.
struct Saved {
    keyring: Keyring,
    // One try: if gpg-agent asks again, the saved passphrase was wrong.
    looked_up: bool,
    // The passphrase to save, with its key, once the session ends well.
    pending: Option<(String, Zeroizing<Vec<u8>>)>,
}

/// Serves one pinentry session: greets, then answers commands from `input`
/// on `output` until BYE or end of input.
pub fn serve(
    mut dialog: Dialog,
    keyring: Keyring,
    mut input: impl BufRead,
    output: impl Write,
) -> io::Result<()> {
    let mut w = Writer::new(output);
    w.ok(Some(&format!(
        "Pleased to meet you, process {}",
        process::id()
    )))?;

    let mut state = State::default();
    let mut saved = Saved {
        keyring,
        looked_up: false,
        pending: None,
    };
    let mut line = Vec::new();
    loop {
        match read_line_limited(&mut input, &mut line, MAX_LINE)? {
            LineRead::Eof => return Ok(()),
            LineRead::TooLong => {
                w.err(ERR_LINE_TOO_LONG, "Line too long")?;
                continue;
            }
            LineRead::Line => {}
        }
        let (cmd, arg) = split_command(&line);
        if cmd.is_empty() || cmd.starts_with('#') {
            continue;
        }
        match state.apply(&cmd, arg) {
            Ok(true) => {
                w.ok(None)?;
                continue;
            }
            Err(msg) => {
                w.err(ERR_INV_VALUE, msg)?;
                continue;
            }
            Ok(false) => {}
        }
        match cmd.as_str() {
            "GETPIN" => getpin(&mut dialog, &mut state, &mut saved, &mut w)?,
            "CONFIRM" => {
                let one_button = String::from_utf8_lossy(arg).contains("--one-button");
                let kind = if one_button {
                    Kind::Message
                } else {
                    Kind::Confirm
                };
                confirm(&mut dialog, &mut state, &mut w, kind)?
            }
            "MESSAGE" => confirm(&mut dialog, &mut state, &mut w, Kind::Message)?,
            "GETINFO" => getinfo(&mut w, &String::from_utf8_lossy(arg))?,
            "RESET" => {
                state.reset();
                saved.pending = None;
                w.ok(None)?
            }
            "CLEARPASSPHRASE" => clear_passphrase(&mut saved.keyring, arg, &mut w)?,
            "BYE" => {
                // gpg-agent tries a key's passphrase before it says goodbye,
                // and asks again within the session if it's wrong, so only
                // the last of its tries can get here wrong (it then clears
                // it on the next use). It may be gone already: save before
                // answering.
                if let Some((key, pin)) = saved.pending.take() {
                    saved.keyring.store(&key, &pin);
                }
                w.ok(Some("closing connection"))?;
                return Ok(());
            }
            // Accepted and ignored: quality bar and passphrase generation (not
            // offered by this dialog).
            "SETQUALITYBAR" | "SETQUALITYBAR_TT" | "SETGENPIN" | "SETGENPIN_TT" | "SETREPEATOK"
            | "SETCONSTRAINTS" | "NOP" | "HELP" => w.ok(None)?,
            _ => w.err(ERR_UNKNOWN_CMD, "Unknown IPC command")?,
        }
    }
}

fn getpin<W: Write>(
    dialog: &mut Dialog,
    state: &mut State,
    saved: &mut Saved,
    w: &mut Writer<W>,
) -> io::Result<()> {
    // Being asked again means the last answer wasn't good.
    saved.pending = None;
    let repeat = !state.repeat.is_empty();
    let key = state.keyring_key().map(str::to_string);

    if let Some(key) = &key
        && !repeat
        && state.error.is_empty()
        && !saved.looked_up
        && saved.keyring.is_enabled()
    {
        saved.looked_up = true;
        if let Some(pin) = saved.keyring.lookup(key) {
            w.status("PASSWORD_FROM_CACHE")?;
            w.data(&pin)?;
            return w.ok(None);
        }
    }

    let key = key.filter(|_| saved.keyring.is_enabled());
    let request = if key.is_some() {
        state.request_with_save()
    } else {
        state.request(Kind::GetPin)
    };
    let answer = dialog.ask(&request, state.timeout);
    state.after_prompt();
    let response = match answer {
        Ok(r) => r,
        Err(e) => return dialog_failed(w, &e),
    };
    match response.result.as_str() {
        "ok" => {
            if repeat {
                w.status("PIN_REPEATED")?;
            }
            if let Some(pin) = response.pin.as_ref().filter(|p| !p.is_empty()) {
                w.data(pin)?;
            }
            w.ok(None)?;
            if let (true, Some(key), Some(pin)) = (response.save, key, response.pin)
                && !pin.is_empty()
            {
                saved.pending = Some((key, pin));
            }
            Ok(())
        }
        "cancel" => w.err(ERR_CANCELED, "Operation cancelled"),
        "timeout" => w.err(ERR_TIMEOUT, "Timeout"),
        "busy" => w.err(ERR_PIN_ENTRY, "Another pinentry dialog is open"),
        _ => w.err(
            ERR_PIN_ENTRY,
            response.message.as_deref().unwrap_or("Dialog error"),
        ),
    }
}

/// CLEARPASSPHRASE: gpg-agent was told to forget a key's passphrase.
fn clear_passphrase<W: Write>(
    keyring: &mut Keyring,
    arg: &[u8],
    w: &mut Writer<W>,
) -> io::Result<()> {
    let Some(key) = parse_keyinfo(arg) else {
        return w.err(ERR_INV_VALUE, "Invalid key");
    };
    match keyring.clear(&key) {
        Ok(true) => w.ok(None),
        Ok(false) => w.err(ERR_INV_VALUE, "No saved passphrase"),
        Err(e) => w.err(ERR_GENERAL, &format!("Keyring error: {e}")),
    }
}

fn confirm<W: Write>(
    dialog: &mut Dialog,
    state: &mut State,
    w: &mut Writer<W>,
    kind: Kind,
) -> io::Result<()> {
    let message = matches!(kind, Kind::Message);
    let answer = dialog.ask(&state.request(kind), state.timeout);
    state.after_prompt();
    let response = match answer {
        Ok(r) => r,
        Err(e) => return dialog_failed(w, &e),
    };
    if message {
        return w.ok(None);
    }
    match response.result.as_str() {
        "ok" => w.ok(None),
        "notok" => w.err(ERR_NOT_CONFIRMED, "Not confirmed"),
        "cancel" => w.err(ERR_CANCELED, "Operation cancelled"),
        "timeout" => w.err(ERR_TIMEOUT, "Timeout"),
        "busy" => w.err(ERR_PIN_ENTRY, "Another pinentry dialog is open"),
        _ => w.err(
            ERR_PIN_ENTRY,
            response.message.as_deref().unwrap_or("Dialog error"),
        ),
    }
}

/// The shell went away mid-session (restart, crash): there is no answer,
/// so the request counts as cancelled.
fn dialog_failed<W: Write>(w: &mut Writer<W>, err: &io::Error) -> io::Result<()> {
    match err.kind() {
        io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut => w.err(ERR_TIMEOUT, "Timeout"),
        _ => w.err(ERR_CANCELED, "Operation cancelled"),
    }
}

fn getinfo<W: Write>(w: &mut Writer<W>, what: &str) -> io::Result<()> {
    let value = match what.trim() {
        "version" => env!("CARGO_PKG_VERSION").to_string(),
        "pid" => process::id().to_string(),
        "flavor" => "omarchy".to_string(),
        "ttyinfo" => "- - -".to_string(),
        _ => return w.err(ERR_INV_VALUE, "Unknown value for WHAT"),
    };
    w.data(value.as_bytes())?;
    w.ok(None)
}
