use serde::Serialize;

use crate::assuan::{percent_decode, sanitize_display, strip_mnemonic};

/// Protocol version spoken with the plugin; a plugin from another version
/// rejects the request instead of misreading the PIN.
pub const PROTOCOL_VERSION: u32 = 2;

/// Longest SETTIMEOUT honoured (one day). Keeps the plugin's millisecond
/// timer and our read deadline in range.
pub const MAX_TIMEOUT_SECS: u64 = 86_400;

/// Dialog settings accumulated from SET* commands until the next
/// GETPIN / CONFIRM / MESSAGE.
#[derive(Default)]
pub struct State {
    pub title: String,
    pub desc: String,
    pub prompt: String,
    pub error: String,
    pub ok: String,
    pub cancel: String,
    pub notok: String,
    pub repeat: String,
    pub repeat_error: String,
    pub timeout: u64,
    /// The key the next passphrase is for, as gpg-agent names it. None when
    /// the passphrase may not be saved (smartcard PINs, for one).
    pub keyinfo: Option<String>,
    /// gpg-agent lets passphrases be kept in the keyring.
    pub allow_keyring: bool,
    /// gpg-agent's translated label for saving the passphrase.
    pub save_label: String,
}

#[derive(Serialize)]
pub struct Request<'a> {
    v: u32,
    #[serde(rename = "type")]
    kind: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    title: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    desc: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    prompt: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    error: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    ok: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    cancel: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    notok: &'a str,
    #[serde(skip_serializing_if = "str::is_empty")]
    repeat: &'a str,
    #[serde(rename = "repeatError", skip_serializing_if = "str::is_empty")]
    repeat_error: &'a str,
    #[serde(skip_serializing_if = "is_zero")]
    timeout: u64,
    /// Label of the option to save the passphrase; offered when present.
    #[serde(skip_serializing_if = "str::is_empty")]
    save: &'a str,
}

/// Longest SETKEYINFO taken. A key's is 42 bytes; the ones callers make up
/// for themselves (gpg -c, GET_PASSPHRASE) are short too.
const MAX_KEYINFO: usize = 200;

/// Checks gpg-agent's "n/KEYGRIP" (or "s/", "u/"). It becomes an argument and
/// an attribute, so anything odd just means the passphrase can't be saved.
pub fn parse_keyinfo(arg: &[u8]) -> Option<String> {
    let arg = std::str::from_utf8(arg).ok()?.trim();
    let id = ["n/", "s/", "u/"]
        .iter()
        .find_map(|p| arg.strip_prefix(p))?;
    (!id.is_empty() && arg.len() <= MAX_KEYINFO && arg.bytes().all(|b| b.is_ascii_graphic()))
        .then(|| arg.to_string())
}

fn is_zero(n: &u64) -> bool {
    *n == 0
}

pub enum Kind {
    GetPin,
    Confirm,
    Message,
}

impl State {
    /// Applies a SET* command. Returns false for commands this module
    /// doesn't own.
    pub fn apply(&mut self, cmd: &str, arg: &[u8]) -> Result<bool, &'static str> {
        let text = || sanitize_display(&percent_decode(arg));
        match cmd {
            "SETTITLE" => self.title = text(),
            "SETDESC" => self.desc = text(),
            "SETPROMPT" => self.prompt = text(),
            "SETERROR" => self.error = text(),
            "SETOK" => self.ok = strip_mnemonic(&text()),
            "SETCANCEL" => self.cancel = strip_mnemonic(&text()),
            "SETNOTOK" => self.notok = strip_mnemonic(&text()),
            "SETREPEAT" => {
                let prompt = text();
                self.repeat = if prompt.is_empty() {
                    "Repeat".into()
                } else {
                    prompt
                };
            }
            "SETREPEATERROR" => self.repeat_error = text(),
            "SETTIMEOUT" => {
                let secs: u64 = percent_decode(arg)
                    .trim()
                    .parse()
                    .map_err(|_| "invalid timeout")?;
                self.timeout = secs.min(MAX_TIMEOUT_SECS);
            }
            "SETKEYINFO" => self.keyinfo = parse_keyinfo(arg),
            "OPTION" => self.apply_option(arg),
            _ => return Ok(false),
        }
        Ok(true)
    }

    /// Options this dialog has no use for are accepted and ignored.
    fn apply_option(&mut self, arg: &[u8]) {
        let arg = String::from_utf8_lossy(arg);
        let arg = arg.trim();
        let arg = arg.strip_prefix("--").unwrap_or(arg);
        let (name, value) = arg
            .split_once(|c: char| c == '=' || c.is_whitespace())
            .unwrap_or((arg, ""));
        match name {
            "allow-external-password-cache" => self.allow_keyring = true,
            "default-pwmngr" => self.save_label = strip_mnemonic(&sanitize_display(value.trim())),
            _ => {}
        }
    }

    /// RESET: forgets the texts and the key, but not the options.
    pub fn reset(&mut self) {
        *self = Self {
            allow_keyring: self.allow_keyring,
            save_label: std::mem::take(&mut self.save_label),
            ..Self::default()
        };
    }

    /// The key whose passphrase may be read from and saved in the keyring.
    pub fn keyring_key(&self) -> Option<&str> {
        self.keyinfo.as_deref().filter(|_| self.allow_keyring)
    }

    pub fn request(&self, kind: Kind) -> Request<'_> {
        let (kind, getpin) = match kind {
            Kind::GetPin => ("getpin", true),
            Kind::Confirm => ("confirm", false),
            Kind::Message => ("message", false),
        };
        // The prompt usually ends with a colon for terminal pinentries; as a
        // placeholder it reads better without one.
        let prompt = self.prompt.trim().trim_end_matches(':');
        let repeat = self.repeat.trim().trim_end_matches(':');
        Request {
            v: PROTOCOL_VERSION,
            kind,
            title: &self.title,
            desc: &self.desc,
            prompt: if getpin { prompt } else { "" },
            error: &self.error,
            ok: &self.ok,
            cancel: &self.cancel,
            notok: &self.notok,
            repeat: if getpin { repeat } else { "" },
            repeat_error: if getpin { &self.repeat_error } else { "" },
            timeout: self.timeout,
            save: "",
        }
    }

    /// Like `request(Kind::GetPin)`, also offering to save the passphrase.
    pub fn request_with_save(&self) -> Request<'_> {
        Request {
            save: if self.save_label.trim().is_empty() {
                "Save in password manager"
            } else {
                &self.save_label
            },
            ..self.request(Kind::GetPin)
        }
    }

    /// SETERROR and SETREPEAT apply to the next prompt only, as in the
    /// upstream pinentry.
    pub fn after_prompt(&mut self) {
        self.error.clear();
        self.repeat.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn json(state: &State, kind: Kind) -> serde_json::Value {
        serde_json::to_value(state.request(kind)).unwrap()
    }

    #[test]
    fn builds_getpin_request() {
        let mut s = State::default();
        assert!(s.apply("SETDESC", b"Unlock%0Acard").unwrap());
        assert!(s.apply("SETPROMPT", b"PIN:").unwrap());
        assert!(s.apply("SETOK", b"_OK").unwrap());
        assert!(!s.apply("GETPIN", b"").unwrap());
        let json = serde_json::to_string(&s.request(Kind::GetPin)).unwrap();
        assert_eq!(
            json,
            r#"{"v":2,"type":"getpin","desc":"Unlock\ncard","prompt":"PIN","ok":"OK"}"#
        );
    }

    #[test]
    fn maps_every_set_command() {
        let mut s = State::default();
        for (cmd, arg) in [
            ("SETTITLE", "Title"),
            ("SETDESC", "Desc"),
            ("SETPROMPT", "Prompt:"),
            ("SETERROR", "Error"),
            ("SETOK", "_Yes"),
            ("SETCANCEL", "_Abort"),
            ("SETNOTOK", "_No"),
            ("SETREPEAT", "Again:"),
            ("SETREPEATERROR", "Mismatch"),
            ("SETTIMEOUT", "30"),
        ] {
            assert!(s.apply(cmd, arg.as_bytes()).unwrap(), "{cmd}");
        }
        assert_eq!(
            json(&s, Kind::GetPin),
            serde_json::json!({
                "v": 2, "type": "getpin", "title": "Title", "desc": "Desc",
                "prompt": "Prompt", "error": "Error", "ok": "Yes", "cancel": "Abort",
                "notok": "No", "repeat": "Again", "repeatError": "Mismatch", "timeout": 30,
            })
        );
    }

    #[test]
    fn confirm_and_message_omit_pin_fields() {
        let mut s = State::default();
        s.apply("SETPROMPT", b"PIN:").unwrap();
        s.apply("SETREPEAT", b"").unwrap();
        s.apply("SETREPEATERROR", b"x").unwrap();
        s.apply("SETDESC", b"Sure?").unwrap();
        for kind in [Kind::Confirm, Kind::Message] {
            let v = json(&s, kind);
            assert!(v.get("prompt").is_none() && v.get("repeat").is_none());
            assert!(v.get("repeatError").is_none());
            assert_eq!(v["desc"], "Sure?");
        }
        assert_eq!(json(&s, Kind::Confirm)["type"], "confirm");
        assert_eq!(json(&s, Kind::Message)["type"], "message");
    }

    #[test]
    fn error_and_repeat_are_one_shot() {
        let mut s = State::default();
        s.apply("SETERROR", b"Bad PIN").unwrap();
        s.apply("SETREPEAT", b"").unwrap();
        s.apply("SETDESC", b"stays").unwrap();
        assert_eq!(s.request(Kind::GetPin).repeat, "Repeat");
        s.after_prompt();
        assert!(s.error.is_empty() && s.repeat.is_empty());
        assert_eq!(s.desc, "stays");
    }

    #[test]
    fn caps_and_validates_timeout() {
        let mut s = State::default();
        s.apply("SETTIMEOUT", b" 45 ").unwrap();
        assert_eq!(s.timeout, 45);
        s.apply("SETTIMEOUT", b"99999999999").unwrap();
        assert_eq!(s.timeout, MAX_TIMEOUT_SECS);
        for bad in [&b"soon"[..], b"-1", b"", b"1.5", b"99999999999999999999999"] {
            assert!(s.apply("SETTIMEOUT", bad).is_err(), "{bad:?}");
        }
        assert_eq!(
            s.timeout, MAX_TIMEOUT_SECS,
            "a rejected value keeps the old one"
        );
    }

    #[test]
    fn keyring_needs_the_option_and_a_key() {
        let mut s = State::default();
        s.apply("SETKEYINFO", b"n/ABCDEF").unwrap();
        assert_eq!(s.keyring_key(), None, "gpg-agent didn't allow it");
        s.apply("OPTION", b"allow-external-password-cache").unwrap();
        assert_eq!(s.keyring_key(), Some("n/ABCDEF"));
        s.reset();
        assert_eq!(s.keyring_key(), None, "RESET forgets the key");
        s.apply("SETKEYINFO", b"u/S0123 ").unwrap();
        assert_eq!(s.keyring_key(), Some("u/S0123"), "but not the option");
        s.apply("SETKEYINFO", b"--clear").unwrap();
        assert_eq!(s.keyring_key(), None);
    }

    #[test]
    fn rejects_odd_keyinfo() {
        let long = format!("n/{}", "A".repeat(MAX_KEYINFO));
        for bad in [
            "",
            "n/",
            "x/ABC",
            "ABC",
            "--label=x",
            "n/A B",
            "n/A\tB",
            "n/é",
            &long,
        ] {
            assert_eq!(parse_keyinfo(bad.as_bytes()), None, "{bad:?}");
        }
        assert_eq!(parse_keyinfo(b"n/\xFF"), None);
    }

    #[test]
    fn save_label_comes_from_gpg_agent() {
        let mut s = State::default();
        let label =
            |s: &State| serde_json::to_value(s.request_with_save()).unwrap()["save"].clone();
        assert_eq!(label(&s), "Save in password manager");
        s.apply(
            "OPTION",
            "default-pwmngr=_Salvar\u{202E} no chaveiro".as_bytes(),
        )
        .unwrap();
        s.apply("OPTION", b"ttyname /dev/pts/1").unwrap();
        s.apply("OPTION", b"grab").unwrap();
        assert_eq!(label(&s), "Salvar no chaveiro");
        assert!(json(&s, Kind::GetPin).get("save").is_none());
    }

    #[test]
    fn sanitizes_texts() {
        let mut s = State::default();
        s.apply(
            "SETDESC",
            "Key of Mallory %E2%80%AEgpj.exe%1B[2J".as_bytes(),
        )
        .unwrap();
        s.apply("SETTITLE", b"a%0Db").unwrap();
        s.apply("SETOK", b"%E2%81%A6_Sign").unwrap();
        assert_eq!(s.desc, "Key of Mallory gpj.exe[2J");
        assert_eq!(s.title, "ab");
        assert_eq!(s.ok, "Sign");
    }
}
