import QtQuick
import Quickshell.Io

// Puts the Kerma app on this computer once the plugin is enabled, and again
// whenever the plugin is updated. The build runs in the background with the
// plugin's own install script, for the current user only (~/.local), so no
// password is needed. If build tools are missing, a notification offers to
// add them in a terminal, where pacman can ask for the password.
Item {
  id: root

  function localPath(name) {
    return decodeURIComponent(Qt.resolvedUrl(name).toString().replace(/^file:\/\//, ""))
  }
  readonly property string installer: localPath("install")

  function check() {
    if (!statusProbe.running && !build.running)
      statusProbe.running = true
  }

  function notify(args) {
    const n = notifier.createObject(root, { command: ["notify-send", "--app-name=Kerma", "--icon=kerma"].concat(args) })
    n.running = true
  }

  Component.onCompleted: check()

  // `omarchy plugin update` moves the checkout to a new commit; look again
  // once it settles.
  FileView {
    path: root.localPath("../.git/logs/HEAD")
    watchChanges: true
    printErrors: false
    onFileChanged: settle.restart()
  }
  FileView {
    path: root.localPath("../manifest.json")
    watchChanges: true
    printErrors: false
    onFileChanged: settle.restart()
  }
  Timer {
    id: settle
    interval: 1500
    onTriggered: root.check()
  }

  Process {
    id: statusProbe
    command: [root.installer, "--status"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: {
        const status = text.trim()
        if (status === "build")
          build.running = true
        else if (status === "needs-tools")
          toolsPrompt.running = true
      }
    }
  }

  Process {
    id: build
    property bool started: false
    command: [root.installer, "--quiet"]
    stderr: StdioCollector { id: buildErrors; waitForEnd: true }
    stdout: SplitParser {
      onRead: function(line) {
        if (String(line).indexOf("Building") === 0) {
          build.started = true
          root.notify(["Встановлення «Керми»", "Збираю застосунок налаштувань. Перший раз це займе кілька хвилин."])
        }
      }
    }
    onRunningChanged: if (running) started = false
    onExited: function(exitCode) {
      if (exitCode === 4 || (exitCode === 0 && !started))
        return
      if (exitCode === 0)
        root.notify(["«Керма» готова", "Відкрийте «Налаштування (Керма)» в меню застосунків (Super + Space)."])
      else if (exitCode === 3)
        toolsPrompt.running = true
      else
        root.notify(["--urgency=critical", "Не вдалося зібрати «Керму»",
                     buildErrors.text.trim().split("\n").slice(-3).join("\n") || ("Запустіть у терміналі: " + root.installer)])
    }
  }

  Process {
    id: toolsPrompt
    command: ["notify-send", "--app-name=Kerma", "--icon=kerma", "--wait", "--action=install=Встановити",
              "«Керма» потребує інструментів збирання", "Бракує пакетів для збирання (Qt 6, gcc, make, lua, jq). Встановити їх у терміналі?"]
    stdout: StdioCollector {
      waitForEnd: true
      onStreamFinished: {
        if (text.trim() === "install") {
          terminal.command = ["omarchy-launch-floating-terminal-with-presentation",
                              "'" + root.installer.replace(/'/g, "'\\''") + "'"]
          terminal.running = true
        }
      }
    }
  }

  Process { id: terminal }

  Component {
    id: notifier
    Process {
      onExited: destroy()
    }
  }
}
