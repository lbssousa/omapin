use std::io::{BufRead, BufReader, Write};
use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::UnixListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_omapin");

/// What the fake dialog does with the next request.
enum Answer {
    /// Replies with this line (a newline is added) and closes, like the plugin.
    Line(String),
    /// Writes these bytes as they are and closes.
    Raw(Vec<u8>),
    /// Reads the request and never answers.
    Hang,
}

fn line(json: &str) -> Answer {
    Answer::Line(json.to_string())
}

fn pin_reply(pin: &str) -> Answer {
    let mut encoded = String::new();
    for &b in pin.as_bytes() {
        if b.is_ascii_alphanumeric() || b"-_.!~*'()".contains(&b) {
            encoded.push(b as char);
        } else {
            encoded.push_str(&format!("%{b:02X}"));
        }
    }
    Answer::Line(format!(r#"{{"result":"ok","pin":"{encoded}"}}"#))
}

struct FakeDialog {
    socket: PathBuf,
    requests: mpsc::Receiver<serde_json::Value>,
    connections: Arc<AtomicUsize>,
    _dir: tempfile::TempDir,
}

/// Fake shell plugin: answers each request with the next scripted answer,
/// reports the requests it saw and counts connections. Connections that
/// send nothing (a session that never prompts) are only counted.
fn fake_dialog(answers: Vec<Answer>) -> FakeDialog {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("s");
    let listener = UnixListener::bind(&socket).unwrap();
    let (tx, requests) = mpsc::channel();
    let connections = Arc::new(AtomicUsize::new(0));
    let counter = connections.clone();
    thread::spawn(move || {
        let mut answers = answers.into_iter();
        let mut hung = Vec::new();
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            counter.fetch_add(1, Ordering::SeqCst);
            let mut request = String::new();
            if BufReader::new(&stream).read_line(&mut request).unwrap() == 0 {
                continue;
            }
            let _ = tx.send(serde_json::from_str(&request).unwrap());
            match answers.next() {
                Some(Answer::Line(l)) => {
                    let _ = writeln!(stream, "{l}");
                }
                Some(Answer::Raw(bytes)) => {
                    let _ = stream.write_all(&bytes);
                }
                Some(Answer::Hang) => hung.push(stream),
                None => {}
            }
        }
    });
    FakeDialog {
        socket,
        requests,
        connections,
        _dir: dir,
    }
}

fn run_with(socket: &Path, script: &[u8]) -> Output {
    // Never the real secret-tool: tests must not touch the user's keyring.
    run_with_keyring(socket, Path::new("/nonexistent/secret-tool"), script)
}

fn run_with_keyring(socket: &Path, secret_tool: &Path, script: &[u8]) -> Output {
    let mut child = Command::new(BIN)
        .env("OMAPIN_SOCKET", socket)
        .env("OMAPIN_SECRET_TOOL", secret_tool)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child.stdin.take().unwrap().write_all(script).unwrap();
    child.wait_with_output().unwrap()
}

/// Runs a script and returns the response lines after the greeting.
fn run(dialog: &FakeDialog, script: &str) -> Vec<String> {
    let out = run_with(&dialog.socket, script.as_bytes());
    assert!(out.status.success(), "exit status {:?}", out.status);
    let text = String::from_utf8(out.stdout).unwrap();
    let mut lines = text.lines().map(str::to_string);
    let greeting = lines.next().unwrap();
    assert!(greeting.starts_with("OK Pleased to meet you"), "{greeting}");
    lines.collect()
}

fn decode_data(lines: &[String]) -> Vec<u8> {
    let mut out = Vec::new();
    for l in lines.iter().filter_map(|l| l.strip_prefix("D ")) {
        let b = l.as_bytes();
        let mut i = 0;
        while i < b.len() {
            if b[i] == b'%' {
                out.push(u8::from_str_radix(&l[i + 1..i + 3], 16).unwrap());
                i += 3;
            } else {
                out.push(b[i]);
                i += 1;
            }
        }
    }
    out
}

#[test]
fn getpin_returns_escaped_pin() {
    let d = fake_dialog(vec![pin_reply("ab%c")]);
    let lines = run(
        &d,
        "SETDESC Hello%0AWorld\nSETPROMPT PIN:\nSETOK _Unlock\nGETPIN\nBYE\n",
    );
    assert_eq!(
        lines,
        ["OK", "OK", "OK", "D ab%25c", "OK", "OK closing connection"]
    );

    let req = d.requests.recv().unwrap();
    assert_eq!(req["v"], 2);
    assert_eq!(req["type"], "getpin");
    assert_eq!(req["desc"], "Hello\nWorld");
    assert_eq!(req["prompt"], "PIN");
    assert_eq!(req["ok"], "Unlock");
}

#[test]
fn tricky_and_long_pins_survive_exactly() {
    let long: String = "ç%\"\\\n🔑x".repeat(120); // well over one 1000-byte D line
    for pin in ["a\"b\\c", "sénha 🔑", "%0A%", "tab\there", long.as_str()] {
        let d = fake_dialog(vec![pin_reply(pin)]);
        let lines = run(&d, "GETPIN\n");
        assert_eq!(lines.last().map(String::as_str), Some("OK"), "{pin:?}");
        for l in &lines {
            assert!(l.len() < 1000, "line of {} bytes", l.len());
        }
        assert_eq!(decode_data(&lines), pin.as_bytes(), "{pin:?}");
    }
}

#[test]
fn empty_pin_sends_no_data_line() {
    let d = fake_dialog(vec![line(r#"{"result":"ok","pin":""}"#)]);
    assert_eq!(run(&d, "GETPIN\n"), ["OK"]);
}

#[test]
fn cancel_timeout_and_repeat() {
    let d = fake_dialog(vec![
        line(r#"{"result":"cancel"}"#),
        line(r#"{"result":"timeout"}"#),
        pin_reply("x"),
        line(r#"{"result":"ok"}"#),
    ]);
    let lines = run(
        &d,
        "SETERROR Bad PIN\nGETPIN\nGETPIN\nSETREPEAT Again:\nGETPIN\nGETPIN\n",
    );
    assert_eq!(
        lines,
        [
            "OK",
            "ERR 83886179 Operation cancelled",
            "ERR 83886142 Timeout",
            "OK",
            "S PIN_REPEATED",
            "D x",
            "OK",
            "OK",
        ]
    );

    assert_eq!(d.requests.recv().unwrap()["error"], "Bad PIN");
    assert!(
        d.requests.recv().unwrap().get("error").is_none(),
        "SETERROR is one-shot"
    );
    assert_eq!(d.requests.recv().unwrap()["repeat"], "Again");
    assert!(
        d.requests.recv().unwrap().get("repeat").is_none(),
        "SETREPEAT is one-shot"
    );
}

#[test]
fn confirm_and_message() {
    let d = fake_dialog(vec![
        line(r#"{"result":"ok"}"#),
        line(r#"{"result":"notok"}"#),
        line(r#"{"result":"cancel"}"#),
        line(r#"{"result":"cancel"}"#),
        line(r#"{"result":"timeout"}"#),
    ]);
    let lines = run(
        &d,
        "CONFIRM\nCONFIRM\nCONFIRM\nCONFIRM --one-button\nMESSAGE\n",
    );
    assert_eq!(
        lines,
        [
            "OK",
            "ERR 83886194 Not confirmed",
            "ERR 83886179 Operation cancelled",
            "OK",
            "OK",
        ]
    );
    for _ in 0..3 {
        assert_eq!(d.requests.recv().unwrap()["type"], "confirm");
    }
    assert_eq!(d.requests.recv().unwrap()["type"], "message");
    assert_eq!(d.requests.recv().unwrap()["type"], "message");
}

#[test]
fn dialog_errors_map_to_assuan_errors() {
    let d = fake_dialog(vec![
        line(r#"{"result":"busy"}"#),
        line(r#"{"result":"error","message":"unsupported request"}"#),
        line(r#"{"result":"surprise"}"#),
        line("not json"),
    ]);
    let lines = run(&d, "GETPIN\nGETPIN\nCONFIRM\nGETPIN\n");
    assert_eq!(
        lines,
        [
            "ERR 83886166 Another pinentry dialog is open",
            "ERR 83886166 unsupported request",
            "ERR 83886166 Dialog error",
            "ERR 83886179 Operation cancelled",
        ]
    );
}

#[test]
fn dialog_messages_cannot_inject_assuan_lines() {
    let d = fake_dialog(vec![line(
        r#"{"result":"error","message":"x\nD 1234\r\nOK"}"#,
    )]);
    let lines = run(&d, "GETPIN\n");
    assert_eq!(lines, ["ERR 83886166 x D 1234  OK"]);
}

#[test]
fn oversized_or_missing_replies_are_cancelled() {
    let d = fake_dialog(vec![
        Answer::Raw(vec![b'x'; 70 * 1024]),
        Answer::Raw(vec![]),
    ]);
    let lines = run(&d, "GETPIN\nGETPIN\n");
    assert_eq!(
        lines,
        [
            "ERR 83886179 Operation cancelled",
            "ERR 83886179 Operation cancelled",
        ]
    );
}

#[test]
fn a_hung_dialog_times_out() {
    let d = fake_dialog(vec![Answer::Hang]);
    let started = Instant::now();
    let lines = run(&d, "SETTIMEOUT 1\nGETPIN\n");
    assert_eq!(lines, ["OK", "ERR 83886142 Timeout"]);
    assert!(started.elapsed() < Duration::from_secs(10));
}

#[test]
fn one_connection_per_prompt() {
    let d = fake_dialog(vec![pin_reply("1"), pin_reply("2")]);
    run(&d, "GETPIN\nGETPIN\nBYE\n");
    assert_eq!(d.connections.load(Ordering::SeqCst), 2);

    let d = fake_dialog(vec![]);
    run(&d, "GETINFO version\nBYE\n");
    assert_eq!(d.connections.load(Ordering::SeqCst), 1);
}

#[test]
fn getinfo_and_unknown_commands() {
    let d = fake_dialog(vec![]);
    let lines = run(
        &d,
        "GETINFO flavor\nGETINFO version\nGETINFO pid\nGETINFO nope\nOPTION ttyname=/dev/pts/1\nFROB\n",
    );
    assert_eq!(lines[0], "D omarchy");
    assert_eq!(lines[1], "OK");
    assert_eq!(lines[2], format!("D {}", env!("CARGO_PKG_VERSION")));
    assert!(lines[4].strip_prefix("D ").unwrap().parse::<u32>().is_ok());
    assert_eq!(
        &lines[6..],
        [
            "ERR 83886135 Unknown value for WHAT",
            "OK",
            "ERR 83886355 Unknown IPC command",
        ]
    );
}

#[test]
fn tolerates_case_comments_and_blank_lines() {
    let d = fake_dialog(vec![pin_reply("1")]);
    let lines = run(&d, "# comment\n\nsetprompt PIN:\ngetpin\nbye\n");
    assert_eq!(lines, ["OK", "D 1", "OK", "OK closing connection"]);
    assert_eq!(d.requests.recv().unwrap()["prompt"], "PIN");
}

#[test]
fn reset_clears_the_settings() {
    let d = fake_dialog(vec![pin_reply("1")]);
    run(&d, "SETDESC old\nSETTIMEOUT 9\nRESET\nGETPIN\n");
    let req = d.requests.recv().unwrap();
    assert!(req.get("desc").is_none() && req.get("timeout").is_none());
}

#[test]
fn rejects_bad_timeouts_and_caps_huge_ones() {
    let d = fake_dialog(vec![pin_reply("1")]);
    let lines = run(&d, "SETTIMEOUT abc\nSETTIMEOUT 99999999999\nGETPIN\n");
    assert_eq!(lines[0], "ERR 83886135 invalid timeout");
    assert_eq!(d.requests.recv().unwrap()["timeout"], 86_400);
}

#[test]
fn sanitizes_texts_sent_to_the_dialog() {
    let d = fake_dialog(vec![pin_reply("1")]);
    run(
        &d,
        "SETDESC Key%E2%80%AE of%1B[2J Mallory%0Aline 2\nGETPIN\n",
    );
    assert_eq!(
        d.requests.recv().unwrap()["desc"],
        "Key of[2J Mallory\nline 2"
    );
}

#[test]
fn overlong_lines_are_rejected_and_the_session_goes_on() {
    let d = fake_dialog(vec![]);
    let long = format!("SETDESC {}\n", "x".repeat(2000));
    let lines = run(&d, &format!("{long}GETINFO flavor\n"));
    assert_eq!(lines, ["ERR 83886343 Line too long", "D omarchy", "OK"]);
}

#[test]
fn ends_cleanly_on_eof_without_bye() {
    let d = fake_dialog(vec![]);
    assert_eq!(run(&d, "NOP\n"), ["OK"]);
}

#[test]
fn a_vanished_dialog_counts_as_cancel() {
    // No scripted answers: the fake dialog hangs up after the request.
    let d = fake_dialog(vec![]);
    assert_eq!(run(&d, "GETPIN\n"), ["ERR 83886179 Operation cancelled"]);
}

fn fallback_script(dir: &Path) -> PathBuf {
    let fallback = dir.join("fallback");
    std::fs::write(&fallback, "#!/bin/sh\necho \"OK fallback $*\"\n").unwrap();
    std::fs::set_permissions(&fallback, std::fs::Permissions::from_mode(0o755)).unwrap();
    fallback
}

#[test]
fn falls_back_when_the_socket_is_missing() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(BIN)
        .args(["--display", ":0"])
        .env("OMAPIN_SOCKET", dir.path().join("missing"))
        .env("OMAPIN_FALLBACK", fallback_script(dir.path()))
        .output()
        .unwrap();
    assert_eq!(
        String::from_utf8(out.stdout).unwrap(),
        "OK fallback --display :0\n"
    );
}

#[test]
fn falls_back_outside_a_wayland_session() {
    let dir = tempfile::tempdir().unwrap();
    let out = Command::new(BIN)
        .env_remove("WAYLAND_DISPLAY")
        .env_remove("OMAPIN_SOCKET")
        .env("OMAPIN_FALLBACK", fallback_script(dir.path()))
        .output()
        .unwrap();
    assert_eq!(String::from_utf8(out.stdout).unwrap(), "OK fallback \n");
}

#[test]
fn never_prints_anything_but_protocol_lines() {
    let d = fake_dialog(vec![pin_reply("secret")]);
    let out = run_with(&d.socket, b"GETPIN\n");
    assert!(out.stderr.is_empty());
    let text = String::from_utf8(out.stdout).unwrap();
    assert_eq!(
        text.matches("secret").count(),
        1,
        "the PIN appears once, in its D line"
    );
}

/// A fake secret-tool: logs its arguments, one call per line, keeps what it's
/// given to store, and runs `body` (shell) to answer.
struct FakeKeyring {
    dir: tempfile::TempDir,
}

const FOUND: &str = r#"[ "$1" = lookup ] && printf 's\303\251 %%cret'; exit 0"#;
const NOT_FOUND: &str = r#"[ "$1" = store ]"#;
const BROKEN: &str = "echo 'secret-tool: Cannot autolaunch D-Bus' >&2; exit 1";

fn fake_keyring(body: &str) -> FakeKeyring {
    let dir = tempfile::tempdir().unwrap();
    let tool = dir.path().join("secret-tool");
    let home = dir.path().display();
    let script = format!(
        "#!/bin/sh\necho \"$*\" >> '{home}/calls'\n\
         [ \"$1\" = store ] && cat > '{home}/stored'\n{body}\n"
    );
    // Written by another process: a file this one has open for writing can be
    // inherited by a test forking at that moment, and then it can't run
    // ("text file busy").
    let mut writer = Command::new("/bin/sh")
        .args(["-c", "cat > \"$0\" && chmod 755 \"$0\""])
        .arg(&tool)
        .stdin(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = writer.stdin.take().unwrap();
    input.write_all(script.as_bytes()).unwrap();
    drop(input);
    assert!(writer.wait().unwrap().success());
    FakeKeyring { dir }
}

impl FakeKeyring {
    fn run(&self, dialog: &FakeDialog, script: &str) -> Vec<String> {
        let out = run_with_keyring(
            &dialog.socket,
            &self.dir.path().join("secret-tool"),
            script.as_bytes(),
        );
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        text.lines().skip(1).map(str::to_string).collect()
    }

    fn calls(&self) -> Vec<String> {
        std::fs::read_to_string(self.dir.path().join("calls"))
            .unwrap_or_default()
            .lines()
            .map(str::to_string)
            .collect()
    }

    fn stored(&self) -> Option<String> {
        std::fs::read_to_string(self.dir.path().join("stored")).ok()
    }
}

const ALLOW: &str = "OPTION allow-external-password-cache\n";
const KEY: &str = "SETKEYINFO n/ABCDEF\n";
const LOOKUP: &str = "lookup xdg:schema org.gnupg.Passphrase keygrip n/ABCDEF";
const SAVE_REPLY: &str = r#"{"result":"ok","pin":"hunter%202","save":true}"#;

#[test]
fn a_saved_passphrase_answers_without_a_dialog() {
    let dialog = fake_dialog(vec![]);
    let keyring = fake_keyring(FOUND);
    let lines = keyring.run(&dialog, &format!("{ALLOW}{KEY}GETPIN\nBYE\n"));
    assert_eq!(lines[2], "S PASSWORD_FROM_CACHE");
    assert_eq!(decode_data(&lines), "sé %cret".as_bytes());
    assert_eq!(lines[4], "OK");
    assert!(dialog.requests.try_recv().is_err(), "no dialog");
    assert_eq!(keyring.calls(), [LOOKUP], "and nothing saved again");
}

#[test]
fn a_wrong_saved_passphrase_is_tried_once() {
    let dialog = fake_dialog(vec![line(SAVE_REPLY), pin_reply("x")]);
    let keyring = fake_keyring(FOUND);
    // The last GETPIN has no error, so only the once-per-session rule
    // keeps it from being answered by the keyring.
    let script = format!("{ALLOW}{KEY}GETPIN\nSETERROR Bad\nGETPIN\nGETPIN\n");
    let lines = keyring.run(&dialog, &script);
    let cached = lines.iter().filter(|l| *l == "S PASSWORD_FROM_CACHE");
    assert_eq!(cached.count(), 1);
    assert_eq!(keyring.calls(), [LOOKUP]);
    let request = dialog.requests.recv().unwrap();
    assert_eq!(request["error"], "Bad");
    assert_eq!(request["save"], "Save in password manager");
}

#[test]
fn the_keyring_is_left_alone_unless_allowed() {
    for setup in [
        KEY.to_string(),
        ALLOW.to_string(),
        format!("{ALLOW}SETKEYINFO --clear\n"),
        format!("{ALLOW}SETKEYINFO --label=x\n"),
        format!("{ALLOW}{KEY}RESET\n"),
    ] {
        // Even a dialog that says "save" without being asked changes nothing.
        let dialog = fake_dialog(vec![line(SAVE_REPLY)]);
        let keyring = fake_keyring(FOUND);
        let lines = keyring.run(&dialog, &format!("{setup}GETPIN\nBYE\n"));
        assert_eq!(decode_data(&lines), b"hunter 2", "{setup:?}");
        assert!(dialog.requests.recv().unwrap().get("save").is_none());
        assert!(keyring.calls().is_empty(), "{setup:?}");
    }
}

#[test]
fn an_error_or_a_new_passphrase_skips_the_lookup() {
    for setup in ["SETERROR Bad\n", "SETREPEAT Again\n"] {
        let dialog = fake_dialog(vec![pin_reply("x")]);
        let keyring = fake_keyring(FOUND);
        keyring.run(&dialog, &format!("{ALLOW}{KEY}{setup}GETPIN\nBYE\n"));
        assert!(dialog.requests.recv().unwrap().get("save").is_some());
        assert!(keyring.calls().is_empty(), "{setup:?}");
    }
}

#[test]
fn saves_when_the_session_ends_well() {
    let dialog = fake_dialog(vec![line(SAVE_REPLY)]);
    let keyring = fake_keyring(NOT_FOUND);
    let label = "OPTION default-pwmngr=_Salvar no chaveiro\n";
    keyring.run(&dialog, &format!("{ALLOW}{label}{KEY}GETPIN\nBYE\n"));
    assert_eq!(
        dialog.requests.recv().unwrap()["save"],
        "Salvar no chaveiro"
    );
    assert_eq!(
        keyring.calls(),
        [
            LOOKUP,
            "store --label=GnuPG: n/ABCDEF --collection=default xdg:schema \
             org.gnupg.Passphrase stored-by GnuPG Pinentry keygrip n/ABCDEF",
        ]
    );
    assert_eq!(keyring.stored().as_deref(), Some("hunter 2"));
}

#[test]
fn saves_only_the_last_passphrase_and_only_if_still_asked_to() {
    let right = r#"{"result":"ok","pin":"right","save":true}"#;
    let cancel = r#"{"result":"cancel"}"#;
    let retry = "GETPIN\nSETERROR Bad\nGETPIN\nBYE\n";
    for (answers, script, stored) in [
        (vec![line(SAVE_REPLY), line(right)], retry, Some("right")),
        (vec![line(SAVE_REPLY), pin_reply("right")], retry, None),
        (vec![line(SAVE_REPLY), line(cancel)], retry, None),
        (vec![pin_reply("x")], "GETPIN\nBYE\n", None),
        (
            vec![line(r#"{"result":"ok","pin":"","save":true}"#)],
            "GETPIN\nBYE\n",
            None,
        ),
        (vec![line(SAVE_REPLY)], "GETPIN\nRESET\nBYE\n", None),
        // gpg-agent went away without a goodbye.
        (vec![line(SAVE_REPLY)], "GETPIN\n", None),
    ] {
        let dialog = fake_dialog(answers);
        let keyring = fake_keyring(NOT_FOUND);
        keyring.run(&dialog, &format!("{ALLOW}{KEY}{script}"));
        assert_eq!(keyring.stored().as_deref(), stored, "{script:?}");
    }
}

#[test]
fn a_broken_keyring_never_gets_in_the_way() {
    let keyring = fake_keyring(BROKEN);
    let broken = keyring.dir.path().join("secret-tool");
    for (tool, calls) in [
        (broken.as_path(), 1),
        (Path::new("/nonexistent/secret-tool"), 0),
    ] {
        let dialog = fake_dialog(vec![line(SAVE_REPLY)]);
        let script = format!("{ALLOW}{KEY}GETPIN\nBYE\n");
        let before = keyring.calls().len();
        let out = run_with_keyring(&dialog.socket, tool, script.as_bytes());
        assert!(out.status.success());
        let text = String::from_utf8(out.stdout).unwrap();
        assert!(text.contains("\nD hunter 2\nOK\n"), "{text}");
        let request = dialog.requests.recv().unwrap();
        assert!(request.get("save").is_none(), "no longer offered");
        assert_eq!(keyring.calls().len() - before, calls);
        let log = String::from_utf8(out.stderr).unwrap();
        assert!(log.contains("in the keyring"), "{log}");
    }
}

#[test]
fn a_failed_save_keeps_the_passphrase_out_of_the_log() {
    let dialog = fake_dialog(vec![line(SAVE_REPLY)]);
    let keyring = fake_keyring("[ \"$1\" = lookup ] && exit 1; echo locked >&2; exit 1");
    let out = run_with_keyring(
        &dialog.socket,
        &keyring.dir.path().join("secret-tool"),
        format!("{ALLOW}{KEY}GETPIN\nBYE\n").as_bytes(),
    );
    assert!(out.status.success());
    let log = String::from_utf8(out.stderr).unwrap();
    assert!(
        log.contains("couldn't save") && log.contains("locked"),
        "{log}"
    );
    assert!(!log.contains("hunter"));
    assert!(!keyring.calls().join("\n").contains("hunter"));
}

#[test]
fn an_oversized_saved_passphrase_is_ignored() {
    let dialog = fake_dialog(vec![pin_reply("typed")]);
    let keyring = fake_keyring("head -c 100000 /dev/zero | tr '\\0' x");
    let lines = keyring.run(&dialog, &format!("{ALLOW}{KEY}GETPIN\nBYE\n"));
    assert_eq!(decode_data(&lines), b"typed");
}

#[test]
fn clearpassphrase_removes_the_saved_one() {
    let dialog = fake_dialog(vec![]);
    for (body, arg, reply) in [
        ("exit 0", "n/ABCDEF", "OK"),
        ("exit 1", "n/ABCDEF", "ERR 83886135 No saved passphrase"),
        (BROKEN, "n/ABCDEF", "ERR 83886081 Keyring error:"),
        ("exit 0", "nonsense", "ERR 83886135 Invalid key"),
    ] {
        let keyring = fake_keyring(body);
        let lines = keyring.run(&dialog, &format!("CLEARPASSPHRASE {arg}\n"));
        assert!(lines[0].starts_with(reply), "{lines:?}");
        if arg == "nonsense" {
            assert!(keyring.calls().is_empty());
        } else {
            assert_eq!(
                keyring.calls(),
                ["clear xdg:schema org.gnupg.Passphrase keygrip n/ABCDEF"]
            );
        }
    }
}
