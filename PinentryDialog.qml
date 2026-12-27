import QtQuick
import Quickshell
import Quickshell.Wayland
import qs.Commons
import qs.Commons as Commons
import qs.Ui
import "FieldEditor.js" as FieldEditor
import "PinentryText.js" as PinentryText

// Every request has the polkit agent's anatomy
// (/usr/share/omarchy/shell/plugins/polkit/PolkitAgent.qml): a title pill
// with gpg-agent's description, its first line heading and the others
// dimmer (and gpg-agent's error, in red, over them); a one-row card, which
// is a field, the buttons of a confirmation or a lone glyph in a square;
// and a pill under it (Cancel once the pointer moves, or a message's OK).
// Same layer, scrim, card surface, [polkit] colours and failure shake.
Item {
  id: root

  Commons.Translations { id: strings; directory: Qt.resolvedUrl("i18n") }

  signal finished(string result, string pin, bool save)

  property string mode: "getpin"
  property string title: ""
  property string desc: ""
  property string prompt: ""
  property string error: ""
  property string okLabel: ""
  property string cancelLabel: ""
  property string notokLabel: ""
  property string repeatPrompt: ""
  property string repeatError: ""
  property int timeout: 0
  // gpg-agent allows saving the passphrase in the keyring. Off for every
  // prompt: saving is asked for. The label is the plugin's own.
  property bool offerSave: false
  property bool saveChecked: false
  // What's typed shows in clear. The protocol never says whether a GETPIN
  // asks for a secret: gpg-agent's always do, but a program calling the
  // pinentry itself may ask for a one-time code or a name. So, like the
  // stock pinentries, the field offers to show what's typed, and every
  // request starts hidden.
  property bool revealed: false

  property bool shown: false
  property bool closing: false
  property bool errorFlash: false
  property string localError: ""
  property int shakeOffset: 0
  // The Cancel pill under the card, shown once the pointer moves.
  property bool cancelRevealed: false

  property string fontFamily: Style.font.menuFamily
  property color accent: Commons.Color.polkit.accent
  property color background: Commons.Color.polkit.background
  property color foreground: Commons.Color.polkit.text
  property color textError: Commons.Color.polkit.textError
  property var borderSpec: Border.surfaceSpec("polkit", errorFlash ? "border-error" : "border", errorFlash ? Commons.Color.polkit.borderError : Commons.Color.polkit.border, Math.max(1, Style.space(2)), "border-alpha")
  property color scrim: Commons.Color.polkit.scrim
  readonly property int contentMargin: Style.spacing.panelPadding
  readonly property int fieldHeight: Math.max(Style.space(42), Style.spacing.controlHeight)
  readonly property bool wantsPin: mode === "getpin"
  readonly property bool choiceCard: mode === "confirm"
  readonly property bool glyphCard: mode === "message"
  readonly property string shownError: localError || error

  // { heading, details, error }
  readonly property var info: PinentryText.split(title, desc, shownError)
  readonly property string heading: info.heading !== "" ? info.heading : "GnuPG"
  readonly property var details: info.details
  // A message's OK is always there; a confirmation's buttons already cancel.
  readonly property bool bottomPillShown: glyphCard || (wantsPin && cancelRevealed)

  // A row per field, and the option to save under them when it's offered:
  // the only things a card ever adds to polkit's one row.
  readonly property int rowGap: Style.space(10)
  readonly property int rowsHeight: fieldHeight
    + (wantsPin && repeatPrompt !== "" ? rowGap + fieldHeight : 0)
    + (wantsPin && offerSave ? rowGap + saveRow.height : 0)
  readonly property int cardHeight: panel.height > 0 ? Math.min(rowsHeight + contentMargin * 2, panel.height - Style.gapsOut * 2) : rowsHeight + contentMargin * 2
  readonly property int maxCardWidth: Math.max(Style.space(260), panel.width - Style.gapsOut * 2)
  // A field or a choice is polkit's width, widened (up to 420) when a
  // placeholder or the buttons need it; a glyph, a square.
  readonly property int fieldWidth: Math.min(Style.space(420), Style.space(48) + revealButton.width + Style.space(14)
    + Math.ceil(Math.max(placeholderMetrics.advanceWidth, repeatMetrics.advanceWidth)) + card.contentLeftInset + card.contentRightInset)
  readonly property int choiceWidth: Math.min(Style.space(420), Style.space(40) + Math.ceil(choiceButtons.implicitWidth) + card.contentLeftInset + card.contentRightInset)
  readonly property int cardWidth: glyphCard ? cardHeight
    : Math.min(Math.max(Style.space(312), choiceCard ? choiceWidth : fieldWidth), maxCardWidth)

  TextMetrics {
    id: placeholderMetrics
    font.family: root.fontFamily
    font.pixelSize: Style.font.iconLarge
    text: pinField.placeholder
  }

  TextMetrics {
    id: repeatMetrics
    font.family: root.fontFamily
    font.pixelSize: Style.font.iconLarge
    text: root.repeatPrompt
  }

  PointerMoveGate {
    id: pointerGate
    threshold: 8
  }

  function open(req) {
    closeTimer.stop()
    closing = false
    mode = String(req.type || "getpin")
    title = String(req.title || "")
    desc = String(req.desc || "")
    prompt = String(req.prompt || "")
    error = String(req.error || "")
    okLabel = String(req.ok || "")
    cancelLabel = String(req.cancel || "")
    notokLabel = String(req.notok || "")
    repeatPrompt = String(req.repeat || "")
    repeatError = String(req.repeatError || "")
    // Capped at one day, like the client does: Timer.interval is an int.
    timeout = Math.min(86400, Math.max(0, Math.floor(Number(req.timeout) || 0)))
    offerSave = String(req.save || "") !== ""
    revealed = false
    localError = ""
    clearInputs()
    hideCancel()
    errorTimer.stop()
    errorFlash = false
    shown = true
    if (timeout > 0) {
      timeoutTimer.interval = timeout * 1000
      timeoutTimer.restart()
    }
    if (error) triggerFailureFeedback()
    Qt.callLater(refocus)
  }

  // Hides the dialog without answering (the client went away).
  function close() {
    timeoutTimer.stop()
    clearInputs()
    if (!shown) return
    closing = true
    shown = false
    closeTimer.restart()
  }

  function clearInputs() {
    pinField.input.text = ""
    repeatField.input.text = ""
    saveChecked = false
    revealed = false
  }

  function hideCancel() {
    cancelRevealed = false
    pointerGate.reset()
  }

  // Tab and Shift+Tab, among the fields, the show button and the save
  // option.
  function moveFocus(step) {
    var stops = [pinField.input]
    if (repeatRow.visible) stops.push(repeatField.input)
    stops.push(revealButton)
    if (saveRow.visible) stops.push(saveRow)
    var at = stops.findIndex(function(item) { return item.activeFocus })
    stops[(at + step + stops.length) % stops.length].forceActiveFocus()
  }

  function respond(result) {
    if (!shown) return
    var pin = ""
    if (result === "ok" && wantsPin) {
      if (repeatPrompt && pinField.input.text !== repeatField.input.text) {
        localError = repeatError || "Passphrases don't match"
        repeatField.input.text = ""
        triggerFailureFeedback()
        return
      }
      pin = pinField.input.text
    }
    var save = result === "ok" && wantsPin && offerSave && saveChecked
    close()
    finished(result, pin, save)
  }

  function refocus() {
    if (!shown) return
    if (choiceCard) {
      // Cancel (or the other refusal) takes the focus: Enter never confirms
      // on its own.
      if (!okButton.activeFocus && !notokButton.activeFocus && !cancelButton.activeFocus) cancelButton.forceActiveFocus()
    } else if (!wantsPin) keyCatcher.forceActiveFocus()
    else if (repeatPrompt && pinField.input.text.length > 0 && repeatField.input.text.length === 0 && localError) repeatField.input.forceActiveFocus()
    else if (!pinField.input.activeFocus && !repeatField.input.activeFocus && !revealButton.activeFocus && !saveRow.activeFocus) pinField.input.forceActiveFocus()
  }

  function triggerFailureFeedback() {
    errorFlash = true
    errorTimer.restart()
    shakeAnimation.restart()
    Qt.callLater(refocus)
  }

  Timer {
    id: timeoutTimer
    repeat: false
    onTriggered: root.respond("timeout")
  }

  Timer {
    id: closeTimer
    interval: 300
    repeat: false
    onTriggered: root.closing = false
  }

  Timer {
    id: errorTimer
    interval: 1200
    repeat: false
    onTriggered: root.errorFlash = false
  }

  SequentialAnimation {
    id: shakeAnimation
    NumberAnimation { target: root; property: "shakeOffset"; to: -8; duration: Style.duration(35); easing.type: Easing.OutQuad }
    NumberAnimation { target: root; property: "shakeOffset"; to: 8; duration: Style.duration(50); easing.type: Easing.InOutQuad }
    NumberAnimation { target: root; property: "shakeOffset"; to: 0; duration: Style.duration(55); easing.type: Easing.OutQuad }
  }

  // The card's leading icon, as polkit's padlock.
  component CardIcon: Text {
    width: Style.space(26)
    height: root.fieldHeight
    color: root.errorFlash ? root.textError : root.accent
    font.family: root.fontFamily
    font.pixelSize: Style.font.iconLarge
    horizontalAlignment: Text.AlignHCenter
    verticalAlignment: Text.AlignVCenter
  }

  component PinField: Item {
    id: field
    property alias input: textInput
    property string placeholder: ""
    signal accepted()

    height: root.fieldHeight

    TextInput {
      id: textInput
      anchors.fill: parent
      verticalAlignment: TextInput.AlignVCenter
      activeFocusOnPress: true
      clip: true
      selectionColor: Util.alpha(root.accent, 0.45)
      selectedTextColor: root.foreground
      font.family: root.fontFamily
      font.pixelSize: Style.font.iconLarge
      // Masked even while revealed: Qt puts a selection on Wayland's primary
      // clipboard, and Ctrl+C on the regular one, only from a Normal field
      // (QQuickTextInputPrivate::copy). Shown, the secret is drawn by
      // revealView below, a plain Text nothing can select.
      echoMode: TextInput.Password
      passwordCharacter: "•"
      // Still focused and still typing while revealed; only its bullets,
      // cursor and selection give way to revealView's.
      opacity: root.revealed ? 0 : 1
      inputMethodHints: Qt.ImhSensitiveData | Qt.ImhNoPredictiveText | Qt.ImhNoAutoUppercase
      color: root.errorFlash ? root.textError : root.foreground
      cursorVisible: activeFocus
      enabled: root.shown
      // Read-only so Qt never reads the clipboard for this field, not
      // even on its own when another client offers text; FieldEditor.js
      // does the typing (and says why).
      readOnly: true
      property int deadKey: 0
      onActiveFocusChanged: deadKey = 0
      onTextChanged: if (text.length === 0) deadKey = 0
      onAccepted: field.accepted()
      Keys.onPressed: function(event) {
        if (event.key === Qt.Key_Escape) {
          root.respond("cancel")
          event.accepted = true
          return
        }
        if (event.key === Qt.Key_Tab || event.key === Qt.Key_Backtab) {
          root.moveFocus(event.key === Qt.Key_Tab ? 1 : -1)
          event.accepted = true
          return
        }
        // Paste and cut do nothing in a read-only field, nor copy in a
        // masked one; consumed here as well so no clipboard route is ever
        // left to Qt.
        if (event.matches(StandardKey.Paste) || event.matches(StandardKey.Cut) || event.matches(StandardKey.Copy)) {
          event.accepted = true
          return
        }
        var r = FieldEditor.key({
          text: text, cursor: cursorPosition,
          selectionStart: selectionStart, selectionEnd: selectionEnd,
          dead: deadKey, secret: true
        }, event, Qt.locale().name)
        deadKey = r.dead
        if (r.handled) {
          if (r.text !== text) {
            text = r.text
            root.hideCancel()
          }
          cursorPosition = r.cursor
          event.accepted = true
        }
      }
    }

    // The revealed secret: a plain Text, which has no selection and so no
    // clipboard path, with the field's cursor and selection drawn over it.
    // Hidden from accessibility, as a password field's text is.
    Item {
      id: revealView
      anchors.fill: parent
      clip: true
      visible: root.revealed
      Accessible.ignored: true

      readonly property real cursorWidth: Math.max(1, Style.space(2))
      readonly property bool alignedRight: textInput.effectiveHorizontalAlignment === TextInput.AlignRight
      property real scroll: 0
      // Where the text starts: scrolled when it overflows, else at the
      // side the field aligns to (the right in a mirrored language).
      readonly property real origin: revealText.width + cursorWidth <= width
          ? (alignedRight ? width - revealText.width - cursorWidth : 0)
          : -scroll

      function xAt(metrics) { return origin + metrics.advanceWidth }

      // Scrolls as the field does: just enough to keep the cursor in view.
      function follow() {
        var room = width - cursorWidth
        var max = Math.max(0, revealText.width - room)
        var cx = beforeCursor.advanceWidth
        var s = Math.min(Math.max(scroll, cx - room), cx, max)
        scroll = Math.max(0, s)
      }

      TextMetrics { id: beforeCursor; font: revealText.font; text: textInput.text.substring(0, textInput.cursorPosition); onAdvanceWidthChanged: revealView.follow() }
      TextMetrics { id: beforeSelection; font: revealText.font; text: textInput.text.substring(0, textInput.selectionStart) }
      TextMetrics { id: throughSelection; font: revealText.font; text: textInput.text.substring(0, textInput.selectionEnd) }
      onWidthChanged: follow()
      onVisibleChanged: follow()

      Rectangle {
        x: revealView.xAt(beforeSelection)
        width: revealView.xAt(throughSelection) - x
        height: revealText.height
        anchors.verticalCenter: parent.verticalCenter
        color: textInput.selectionColor
        visible: textInput.selectionStart !== textInput.selectionEnd
      }

      Text {
        id: revealText
        x: revealView.origin
        anchors.verticalCenter: parent.verticalCenter
        textFormat: Text.PlainText
        text: textInput.text
        color: textInput.color
        font: textInput.font
        onWidthChanged: revealView.follow()
      }

      Rectangle {
        x: revealView.xAt(beforeCursor)
        width: revealView.cursorWidth
        height: Style.space(24)
        anchors.verticalCenter: parent.verticalCenter
        color: root.foreground
        visible: textInput.activeFocus && textInput.text.length > 0
      }
    }

    Text {
      textFormat: Text.PlainText
      anchors.left: parent.left
      anchors.right: parent.right
      anchors.verticalCenter: parent.verticalCenter
      text: field.placeholder
      color: root.foreground
      opacity: 0.36
      font.family: root.fontFamily
      font.pixelSize: Style.font.iconLarge
      elide: Text.ElideRight
      visible: textInput.text.length === 0
    }

    Rectangle {
      width: Math.max(1, Style.space(2))
      height: Style.space(24)
      anchors.left: parent.left
      anchors.verticalCenter: parent.verticalCenter
      color: root.foreground
      visible: textInput.activeFocus && textInput.text.length === 0
    }

    MouseArea {
      anchors.fill: parent
      cursorShape: Qt.IBeamCursor
      onClicked: textInput.forceActiveFocus()
    }
  }

  PanelWindow {
    id: panel
    // Right-to-left languages read this window mirrored.
    Binding { target: panel.contentItem; property: "LayoutMirroring.enabled"; value: Commons.I18n.rightToLeft }
    Binding { target: panel.contentItem; property: "LayoutMirroring.childrenInherit"; value: true }

    visible: root.shown || root.closing
    anchors { top: true; bottom: true; left: true; right: true }
    color: "transparent"
    WlrLayershell.namespace: "omarchy-polkit"
    WlrLayershell.layer: WlrLayer.Overlay
    WlrLayershell.keyboardFocus: root.shown ? WlrKeyboardFocus.Exclusive : WlrKeyboardFocus.None
    exclusionMode: ExclusionMode.Ignore

    HoverHandler {
      onPointChanged: {
        if (hovered && root.shown && !root.cancelRevealed && pointerGate.moved(panel.contentItem, point.position)) {
          root.cancelRevealed = true
        }
      }
    }

    Rectangle {
      anchors.fill: parent
      color: root.scrim
    }

    MouseArea {
      anchors.fill: parent
      onClicked: {
        root.cancelRevealed = true
        root.refocus()
      }
    }

    BorderSurface {
      id: card
      width: root.cardWidth
      height: root.cardHeight
      radius: Style.cornerRadius
      anchors.centerIn: parent
      anchors.horizontalCenterOffset: root.shakeOffset
      color: root.background
      borderSpec: root.borderSpec
      padding: root.contentMargin

      MouseArea { anchors.fill: parent; onClicked: root.refocus() }

      Item {
        id: keyCatcher
        anchors.fill: parent
        focus: true

        Keys.priority: Keys.BeforeItem
        Keys.onPressed: function(event) {
          if (event.key === Qt.Key_Escape) {
            root.respond("cancel")
            event.accepted = true
          } else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) {
            // A field or a message answers Enter; a confirmation takes an
            // explicit OK.
            if (!root.choiceCard) root.respond("ok")
            event.accepted = true
          }
        }
      }

      // A message: the glyph alone, centered.
      OpticalGlyph {
        anchors.centerIn: parent
        width: Math.round(root.fieldHeight * 0.7)
        height: width
        visible: root.glyphCard
        text: "\uf05a"
        fontFamily: root.fontFamily
        fontSize: Math.round(root.fieldHeight * 0.7)
        color: root.errorFlash ? root.textError : root.accent
      }

      Item {
        id: content
        visible: !root.glyphCard
        anchors.fill: parent
        anchors.topMargin: card.contentTopInset
        anchors.rightMargin: card.contentRightInset
        anchors.bottomMargin: card.contentBottomInset
        anchors.leftMargin: card.contentLeftInset

        // Escape from a focused button (the key catcher only sees keys
        // while it has focus itself).
        Keys.onEscapePressed: function(event) {
          root.respond("cancel")
          event.accepted = true
        }

        // The fields: a padlock and what's typed, the repeat under it when
        // gpg-agent asks for one, and the option to save under them.
        Column {
          visible: root.wantsPin
          anchors.fill: parent
          spacing: root.rowGap

          Row {
            width: parent.width
            height: root.fieldHeight
            spacing: Style.space(14)

            CardIcon { text: "\uf023" }

            PinField {
              id: pinField
              width: parent.width - Style.space(54) - revealButton.width
              placeholder: root.prompt || strings.t("omapin.enterPassphrase", "Enter passphrase")
              onAccepted: {
                if (root.repeatPrompt && repeatField.input.text.length === 0) repeatField.input.forceActiveFocus()
                else root.respond("ok")
              }
            }

            // Shows what's typed in both fields, as the network panel's
            // password field does. A click leaves the focus in the field,
            // so typing goes on; Tab reaches it from the keyboard.
            PanelActionButton {
              id: revealButton
              anchors.verticalCenter: parent.verticalCenter
              iconText: root.revealed ? "\udb80\ude09" : "\udb80\ude08"
              tooltipText: root.revealed ? I18n.t("network.hidePassword", "Hide password") : I18n.t("network.showPassword", "Show password")
              foreground: root.foreground
              fontFamily: root.fontFamily
              hasCursor: activeFocus
              onClicked: root.revealed = !root.revealed

              // As on the save option, Space toggles and Enter answers. The
              // button's own Space and Enter handlers take these keys first
              // (and act only when it's focusable, which would let a click
              // take the focus from the field).
              Keys.onSpacePressed: root.revealed = !root.revealed
              Keys.onReturnPressed: root.respond("ok")
              Keys.onEnterPressed: root.respond("ok")
              Keys.onPressed: function(event) {
                if (event.key === Qt.Key_Escape) root.respond("cancel")
                else if (event.key === Qt.Key_Tab) root.moveFocus(1)
                else if (event.key === Qt.Key_Backtab) root.moveFocus(-1)
                else return
                event.accepted = true
              }
            }
          }

          Row {
            id: repeatRow
            visible: root.repeatPrompt.length > 0
            width: parent.width
            height: root.fieldHeight
            spacing: Style.space(14)

            CardIcon { text: "\uf023" }

            PinField {
              id: repeatField
              width: pinField.width
              placeholder: root.repeatPrompt
              onAccepted: root.respond("ok")
            }
          }

          Item {
            id: saveRow
            visible: root.offerSave
            width: parent.width
            height: Math.max(saveSwitch.implicitHeight, saveText.implicitHeight)

            Keys.onPressed: function(event) {
              if (event.key === Qt.Key_Escape) root.respond("cancel")
              else if (event.key === Qt.Key_Return || event.key === Qt.Key_Enter) root.respond("ok")
              else if (event.key === Qt.Key_Space) root.saveChecked = !root.saveChecked
              else if (event.key === Qt.Key_Tab) root.moveFocus(1)
              else if (event.key === Qt.Key_Backtab) root.moveFocus(-1)
              else return
              event.accepted = true
            }

            Text {
              id: saveText
              anchors.left: parent.left
              anchors.right: saveSwitch.left
              anchors.rightMargin: Style.spacing.controlGap
              anchors.verticalCenter: parent.verticalCenter
              textFormat: Text.PlainText
              text: strings.t("omapin.save", "Save in keyring")
              wrapMode: Text.Wrap
              color: root.foreground
              font.family: root.fontFamily
              font.pixelSize: Style.font.bodySmall
            }

            // The row owns the click and the keys; the ring shows its focus.
            ToggleSwitch {
              id: saveSwitch
              anchors.right: parent.right
              anchors.verticalCenter: parent.verticalCenter
              interactive: false
              cursorRing: true
              hasCursor: saveRow.activeFocus
              checked: root.saveChecked
              foreground: root.foreground
              accent: root.accent
            }

            // Leaves the focus where it is, so typing can go on.
            MouseArea {
              anchors.fill: parent
              cursorShape: Qt.PointingHandCursor
              onClicked: root.saveChecked = !root.saveChecked
            }
          }
        }

        // A confirmation: a key, then gpg-agent's buttons. Cancel takes the
        // focus, and Enter never confirms on its own.
        Item {
          visible: root.choiceCard
          anchors.fill: parent

          CardIcon {
            anchors.left: parent.left
            anchors.verticalCenter: parent.verticalCenter
            text: "\udb80\udf06"
          }

          Row {
            id: choiceButtons
            anchors.right: parent.right
            anchors.verticalCenter: parent.verticalCenter
            spacing: Style.spacing.controlGap

            Button {
              id: notokButton
              visible: root.notokLabel.length > 0
              text: root.notokLabel
              bordered: true
              focusable: true
              onClicked: root.respond("notok")
            }
            Button {
              id: cancelButton
              text: root.cancelLabel || I18n.t("common.cancel", "Cancel")
              bordered: true
              focusable: true
              onClicked: root.respond("cancel")
            }
            Button {
              id: okButton
              text: root.okLabel || "OK"
              bordered: true
              focusable: true
              selected: true
              onClicked: root.respond("ok")
            }
          }
        }
      }
    }

    // gpg-agent's description: its first line, and under it, dimmer, the
    // others, with its error in red over them.
    Rectangle {
      id: titlePill
      readonly property bool hasDetails: root.details.length > 0 || root.info.error !== ""
      width: Math.min(Math.ceil(titleMeasure.implicitWidth) + Style.space(24), Math.max(0, panel.width - Style.gapsOut * 2))
      height: Math.max(Style.space(28), titleLines.implicitHeight + Style.space(hasDetails ? 16 : 10))
      anchors.horizontalCenter: card.horizontalCenter
      anchors.bottom: card.top
      anchors.bottomMargin: Style.space(10)
      radius: Style.cornerRadius
      color: root.background
      clip: true

      // The lines at their natural width, which the pill's follows.
      Column {
        id: titleMeasure
        visible: false
        Text { textFormat: Text.PlainText; text: headingText.text; font: headingText.font }
        Text { textFormat: Text.PlainText; text: root.info.error; font.family: root.fontFamily; font.pixelSize: Style.font.bodySmall }
        Repeater {
          model: root.details
          Text { required property string modelData; textFormat: Text.PlainText; text: modelData; font.family: root.fontFamily; font.pixelSize: Style.font.bodySmall }
        }
      }

      Column {
        id: titleLines
        anchors.left: parent.left
        anchors.right: parent.right
        anchors.verticalCenter: parent.verticalCenter
        anchors.leftMargin: Style.space(12)
        anchors.rightMargin: Style.space(12)
        spacing: Style.space(3)

        Text {
          id: headingText
          textFormat: Text.PlainText
          width: parent.width
          maximumLineCount: 1
          text: root.heading
          color: root.foreground
          font.family: root.fontFamily
          font.pixelSize: titlePill.hasDetails ? Style.font.body : Style.font.bodySmall
          horizontalAlignment: Text.AlignHCenter
          elide: titlePill.hasDetails ? Text.ElideRight : Text.ElideMiddle
        }

        // gpg-agent's error (a wrong PIN, the tries left) stays while the
        // request is open.
        Text {
          textFormat: Text.PlainText
          width: parent.width
          visible: text !== ""
          maximumLineCount: 1
          text: root.info.error
          color: root.textError
          font.family: root.fontFamily
          font.pixelSize: Style.font.bodySmall
          horizontalAlignment: Text.AlignHCenter
          elide: Text.ElideRight
        }

        Repeater {
          model: root.details
          Text {
            required property string modelData
            textFormat: Text.PlainText
            width: titleLines.width
            maximumLineCount: 1
            text: modelData
            color: root.foreground
            opacity: 0.6
            font.family: root.fontFamily
            font.pixelSize: Style.font.bodySmall
            horizontalAlignment: Text.AlignHCenter
            elide: Text.ElideMiddle
          }
        }
      }
    }

    // Cancel under a field, once the pointer moves; a message's OK, always.
    Rectangle {
      id: bottomPill
      property real reveal: root.bottomPillShown ? 1 : 0
      Behavior on reveal {
        id: bottomShowing
        enabled: root.shown
        NumberAnimation {
          duration: Style.duration(bottomShowing.targetValue > 0 ? 180 : 120)
          easing.type: Easing.Bezier
          easing.bezierCurve: Style.easeOut
        }
      }
      visible: reveal > 0
      opacity: reveal
      width: Math.ceil(bottomText.implicitWidth) + Style.space(24)
      height: Math.max(Style.space(28), Math.ceil(bottomText.implicitHeight) + Style.space(10))
      anchors.horizontalCenter: card.horizontalCenter
      anchors.top: card.bottom
      anchors.topMargin: Style.space(10)
      radius: Style.cornerRadius
      color: bottomMouse.containsMouse ? Qt.tint(root.background, Style.hoverFillFor(root.foreground, root.accent)) : root.background
      transform: Translate { y: -Style.space(4) * (1 - bottomPill.reveal) }

      Behavior on color { ColorAnimation { duration: Style.duration(120); easing.type: Easing.InOutQuad } }

      Text {
        id: bottomText
        textFormat: Text.PlainText
        anchors.centerIn: parent
        text: root.glyphCard ? (root.okLabel || "OK") : (root.cancelLabel || I18n.t("common.cancel", "Cancel"))
        color: root.foreground
        opacity: bottomMouse.containsMouse ? 1.0 : 0.72
        font.family: root.fontFamily
        font.pixelSize: Style.font.bodySmall
        Behavior on opacity { NumberAnimation { duration: Style.duration(120); easing.type: Easing.InOutQuad } }
      }

      MouseArea {
        id: bottomMouse
        anchors.fill: parent
        enabled: root.bottomPillShown
        hoverEnabled: true
        cursorShape: Qt.PointingHandCursor
        onClicked: root.respond(root.glyphCard ? "ok" : "cancel")
      }
    }
  }
}
