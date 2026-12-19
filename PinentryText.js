.pragma library
// What the dialog's title pill shows of gpg-agent's texts. Every card has
// the polkit agent's anatomy: a title pill over a one-row card. The pill's
// heading is the description's first sentence, the lines after it follow
// dimmer (the key's user ID and ID, the card's number and holder):
//
//   "Please enter the passphrase to unlock the OpenPGP secret key:\n
//    \"Alice <alice@example.org>\"\n255-bit EDDSA key, ID ABCD, created 2025-01-01."
//     -> Please enter the passphrase to unlock the OpenPGP secret key
//        "Alice <alice@example.org>"
//        255-bit EDDSA key, ID ABCD, created 2025-01-01.
//
// gpg-agent writes these texts already in the user's language, so they're
// only split into lines here, never read for their meaning. Texts reach
// the dialog sanitized by the binary and are shown as plain text.

// Runs of white space, newlines included, as one space.
function singleLine(text) {
  return String(text || "").replace(/\s+/g, " ").trim()
}

// A line that ends a sentence or introduces what follows. gpg-agent
// wraps its sentences in the text itself ("Please enter a passphrase to\n
// protect the new key"); a line without these runs on into the next.
var ENDS = /[:.?!…。？！]$/

// The text's lines on one line each, empty ones dropped, gpg-agent's
// wrapped sentences joined back: the first line runs on until a sentence
// ends (or an empty or indented line), and a line ending in a comma
// ("…key, ID ABCD,\ncreated 2025-01-01.") runs into the next.
// Indented lines (an ssh key's fingerprint and comment) stand alone.
function lines(text) {
  var out = []
  var heading = true
  var joinNext = false
  String(text || "").split("\n").forEach(function(raw) {
    var line = singleLine(raw)
    if (line === "") {
      heading = false
      joinNext = false
      return
    }
    var indented = /^\s/.test(raw)
    if (joinNext && !indented) out[out.length - 1] += " " + line
    else {
      if (out.length > 0) heading = false
      out.push(line)
    }
    var last = out[out.length - 1]
    joinNext = !indented && (heading ? !ENDS.test(last) : /,$/.test(last))
    if (indented) heading = false
  })
  return out
}

// The pill's lines: { heading, details, error }. heading is the
// description's first sentence without the colon a prompt ends with, or the
// title when there's no description, or "" (the dialog then says GnuPG).
// When both are set, the title is left out: gpg-agent's description says
// more. details are the description's other lines; error, gpg-agent's
// error on one line.
function split(title, desc, error) {
  var all = lines(desc)
  var heading = all.length > 0 ? all[0] : singleLine(title)
  return {
    heading: heading.replace(/\s*:$/, ""),
    details: all.slice(1),
    error: singleLine(error)
  }
}
