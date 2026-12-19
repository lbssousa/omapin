// Unit tests for PinentryText.js, what the dialog's title pill shows of
// gpg-agent's texts. Run with `node --test tests/pinentry-text.test.mjs`
// (`just test` does).
import assert from "node:assert/strict"
import { readFileSync } from "node:fs"
import { test } from "node:test"

const source = readFileSync(new URL("../PinentryText.js", import.meta.url), "utf8")
  .replace(/^\.pragma library$/m, "")
const PinentryText = new Function(`${source}; return { split, singleLine }`)()

test("a key's passphrase: the request heads, the key follows", () => {
  assert.deepEqual(PinentryText.split("", "Please enter the passphrase to unlock the OpenPGP secret key:\n" +
    "\"Alice <alice@example.org>\"\n255-bit EDDSA key, ID 0123456789ABCDEF,\ncreated 2025-01-01.\n", ""), {
    heading: "Please enter the passphrase to unlock the OpenPGP secret key",
    details: ["\"Alice <alice@example.org>\"", "255-bit EDDSA key, ID 0123456789ABCDEF, created 2025-01-01."],
    error: ""
  })
})

test("in the user's language too, unread", () => {
  const r = PinentryText.split("", "Por favor digite a frase secreta para desbloquear a chave secreta OpenPGP:\n\"Alice\"\n", "")
  assert.equal(r.heading, "Por favor digite a frase secreta para desbloquear a chave secreta OpenPGP")
  assert.deepEqual(r.details, ["\"Alice\""])
})

test("a card's PIN: empty lines go", () => {
  assert.deepEqual(PinentryText.split("", "Please unlock the card\n\nNumber: 0006 12345678\nHolder: Alice\n", ""), {
    heading: "Please unlock the card", details: ["Number: 0006 12345678", "Holder: Alice"], error: ""
  })
})

test("the title heads only without a description", () => {
  assert.equal(PinentryText.split("Unlock", "Body", "").heading, "Body")
  assert.deepEqual(PinentryText.split("Unlock:", "", ""), { heading: "Unlock", details: [], error: "" })
  assert.deepEqual(PinentryText.split("", "", ""), { heading: "", details: [], error: "" })
})

test("the error is one line", () => {
  assert.equal(PinentryText.split("", "x", "Bad PIN\n(2 tries left)").error, "Bad PIN (2 tries left)")
})

test("white space folds", () => {
  assert.equal(PinentryText.singleLine("  a\n\tb  "), "a b")
  assert.deepEqual(PinentryText.split("", "  An ssh process requested the use of key\n  ED25519 SHA256:x\n  (comment)\nDo you want to allow this?", "").details,
    ["ED25519 SHA256:x", "(comment)", "Do you want to allow this?"])
})

test("a sentence gpg-agent wrapped heads whole", () => {
  assert.deepEqual(PinentryText.split("", "Introduza a frase-secreta para\nproteger a sua nova chave", ""), {
    heading: "Introduza a frase-secreta para proteger a sua nova chave", details: [], error: ""
  })
  assert.deepEqual(PinentryText.split("", "You have not entered a passphrase!\nAn empty passphrase is not allowed.", ""), {
    heading: "You have not entered a passphrase!", details: ["An empty passphrase is not allowed."], error: ""
  })
})

test("an ssh key's indented lines stand alone", () => {
  assert.deepEqual(PinentryText.split("", "Please enter the passphrase for the ssh key\n  ED25519 SHA256:x\n  (alice@laptop)", ""), {
    heading: "Please enter the passphrase for the ssh key", details: ["ED25519 SHA256:x", "(alice@laptop)"], error: ""
  })
})
