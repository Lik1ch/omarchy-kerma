#include "backend.h"

#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QProcess>
#include <QRegularExpression>
#include <QStandardPaths>
#include <memory>

#include "i18n.h"
#include "proc.h"

static bool fileContains(const QString &path, const QString &needle) {
    QFile file(path);
    return file.open(QIODevice::ReadOnly) && QString::fromUtf8(file.readAll()).contains(needle);
}

static const QList<QPair<QString, QString>> &fingerNames() {
    static const QList<QPair<QString, QString>> names = {
        {"right-index-finger", "Right index finger"}, {"right-middle-finger", "Right middle finger"},
        {"right-thumb", "Right thumb"}, {"right-ring-finger", "Right ring finger"},
        {"right-little-finger", "Right little finger"}, {"left-index-finger", "Left index finger"},
        {"left-middle-finger", "Left middle finger"}, {"left-thumb", "Left thumb"},
        {"left-ring-finger", "Left ring finger"}, {"left-little-finger", "Left little finger"},
    };
    return names;
}

QVariantList Backend::fingers() const {
    QVariantList list;
    for (const auto &[id, name] : fingerNames())
        list << QVariantMap{{"id", id}, {"name", Tr(name)}};
    return list;
}

// Firmware sets the last byte of the SecureBoot variable to 1 when it is on.
static int secureBootState() {
    const QDir vars("/sys/firmware/efi/efivars");
    const QStringList found = vars.entryList({"SecureBoot-*"}, QDir::Files);
    if (found.isEmpty())
        return -1;
    QFile file(vars.filePath(found.first()));
    if (!file.open(QIODevice::ReadOnly))
        return -1;
    const QByteArray data = file.readAll();
    return data.isEmpty() ? -1 : (data.back() == 1 ? 1 : 0);
}

QVariantMap Backend::securityStatus() const {
    QVariantMap s;
    const QString user = qEnvironmentVariable("USER");

    const ProcResult list = runProc("fprintd-list", {user}, 8000);
    const QString out = list.out + list.err;
    s["fingerprintDevice"] = out.contains("Using device");
    static const QRegularExpression deviceName("on (.+) \\(");
    s["fingerprintDeviceName"] = deviceName.match(out).captured(1).trimmed();
    QStringList enrolled;
    static const QRegularExpression finger(R"(#\d+:\s*(\S+))");
    auto it = finger.globalMatch(out);
    while (it.hasNext())
        enrolled << it.next().captured(1);
    s["enrolled"] = enrolled;

    s["fingerprintSudo"] = fileContains("/etc/pam.d/sudo", "pam_fprintd");
    s["fingerprintPolkit"] = fileContains("/etc/pam.d/polkit-1", "pam_fprintd");
    s["fingerprintLock"] = QFileInfo::exists("/etc/pam.d/omarchy-lock-fingerprint");
    s["fido2"] = fileContains("/etc/pam.d/sudo", "pam_u2f");
    s["firewall"] = runProc("systemctl", {"is-active", "ufw"}).out.trimmed() == "active";
    s["sshd"] = runProc("systemctl", {"is-active", "sshd"}).out.trimmed() == "active";
    s["passwordlessSudo"] = runProc("omarchy", {"sudo", "passwordless", "--active"}).ok;
    s["secureBoot"] = secureBootState();
    s["encrypted"] = runProc("lsblk", {"-no", "TYPE"}).out.split('\n').contains("crypt");
    s["crashReports"] = !runProc("omarchy", {"toggle", "enabled", "crash-capture-off"}).ok;
    s["bluetooth"] = runProc("omarchy", {"bluetooth", "power", "is-on"}).ok;
    return s;
}

// passwd talks to a terminal, so it runs under script(1) for a pty, and each
// password is written when its prompt appears. The C locale keeps the prompts
// predictable; a quality complaint ends it rather than looping on prompts.
void Backend::changePassword(const QString &current, const QString &next) {
    if (m_passwd) {
        return;
    }
    auto *process = new QProcess(this);
    m_passwd = process;
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    env.insert("LC_ALL", "C");
    process->setProcessEnvironment(env);
    process->setProcessChannelMode(QProcess::MergedChannels);

    auto output = std::make_shared<QString>();
    auto answers = std::make_shared<QStringList>(QStringList{current, next, next});
    auto failure = std::make_shared<QString>();

    connect(process, &QProcess::readyRead, this, [process, output, answers, failure] {
        *output += QString::fromUtf8(process->readAll());
        if (output->contains("BAD PASSWORD")) {
            static const QRegularExpression reason("BAD PASSWORD: ([^\r\n]*)");
            *failure = reason.match(*output).captured(1);
            process->kill();
            return;
        }
        static const QRegularExpression prompt("(password|PASSWORD): *$");
        if (prompt.match(output->trimmed() + " ").hasMatch() || output->endsWith(": ")) {
            if (answers->isEmpty()) {
                process->kill();
                return;
            }
            process->write((answers->takeFirst() + "\n").toUtf8());
            output->append("\n");
        }
    });
    connect(process, &QProcess::finished, this, [this, process, output, failure](int code, QProcess::ExitStatus) {
        m_passwd = nullptr;
        QString message;
        bool ok = code == 0 && output->contains("successfully");
        if (ok) {
            message = T("Password changed.");
        } else if (!failure->isEmpty()) {
            static const QHash<QString, QString> reasons = {
                {"The password is shorter than", "The password is too short."},
                {"is a palindrome", "The password is a palindrome."},
                {"too similar to the old one", "The new password is too similar to the old one."},
                {"dictionary word", "The password is based on a dictionary word."},
                {"too simplistic", "The password is too simple."},
                {"fewer than", "The password has too few different characters."},
            };
            message = T("The password was rejected: %1").arg(*failure);
            for (auto it = reasons.begin(); it != reasons.end(); ++it)
                if (failure->contains(it.key())) message = Tr(it.value());
        } else if (output->contains("Authentication token manipulation") || output->contains("Authentication failure")) {
            message = T("The current password is wrong.");
        } else if (output->contains("do not match")) {
            message = T("The passwords don't match.");
        } else {
            message = T("Could not change the password.");
        }
        emit passwordResult(ok, message);
        process->deleteLater();
    });
    process->start("script", {"-qec", "passwd", "/dev/null"});
}

void Backend::enrollFinger(const QString &finger) {
    if (m_enroll)
        return;
    auto *process = new QProcess(this);
    m_enroll = process;
    process->setProcessChannelMode(QProcess::MergedChannels);
    auto passed = std::make_shared<int>(0);
    auto last = std::make_shared<QString>();

    connect(process, &QProcess::readyRead, this, [this, process, passed, last] {
        while (process->canReadLine()) {
            const QString line = QString::fromUtf8(process->readLine()).trimmed();
            if (!line.startsWith("Enroll result:"))
                continue;
            const QString result = line.section(':', 1).trimmed();
            *last = result;
            static const QHash<QString, QString> texts = {
                {"enroll-stage-passed", "Good! Touch the sensor again"},
                {"enroll-retry-scan", "Could not read it, try again"},
                {"enroll-swipe-too-short", "Too fast, try again"},
                {"enroll-finger-not-centered", "Center your finger on the sensor"},
                {"enroll-remove-and-retry", "Lift your finger and touch again"},
                {"enroll-completed", "Fingerprint enrolled"},
                {"enroll-failed", "Could not enroll the fingerprint"},
                {"enroll-data-full", "The sensor's memory is full"},
                {"enroll-duplicate", "This finger is already enrolled"},
            };
            if (result == "enroll-stage-passed")
                ++*passed;
            emit enrollProgress(texts.contains(result) ? Tr(texts.value(result)) : result, *passed);
        }
    });
    connect(process, &QProcess::finished, this, [this, process, last](int code, QProcess::ExitStatus) {
        m_enroll = nullptr;
        const bool ok = code == 0 && *last == "enroll-completed";
        QString message = ok ? T("Fingerprint enrolled.") : T("Fingerprint enrollment did not finish.");
        if (*last == "enroll-duplicate") message = T("This finger is already enrolled.");
        if (*last == "enroll-data-full") message = T("The sensor's memory is full — delete an old fingerprint.");
        emit enrollFinished(ok, message);
        process->deleteLater();
        bump();
    });
    process->start("fprintd-enroll", {"-f", finger});
    emit enrollProgress(T("Touch the fingerprint sensor"), 0);
}

void Backend::cancelEnroll() {
    if (m_enroll) {
        m_enroll->terminate();
        if (!m_enroll->waitForFinished(2000))
            m_enroll->kill();
    }
}

void Backend::deleteFinger(const QString &finger) {
    const ProcResult r = runProc("fprintd-delete", {qEnvironmentVariable("USER"), "-f", finger}, 10000);
    emit notice(r.ok ? T("Fingerprint deleted") : T("Could not delete the fingerprint:\n%1").arg((r.out + r.err).trimmed()), !r.ok);
    bump();
}

// Anything that needs sudo opens in Omarchy's floating terminal, where the
// password (or the fingerprint) can be given.
void Backend::runInTerminal(const QString &action) {
    static const QHash<QString, QString> commands = {
        {"fingerprint-setup", "omarchy-setup-security-fingerprint"},
        {"fingerprint-remove", "omarchy-remove-security-fingerprint"},
        {"fido2-setup", "omarchy-setup-security-fido2"},
        {"fido2-remove", "omarchy-remove-security-fido2"},
        {"sshd-setup", "omarchy-setup-security-sshd"},
        {"sshd-remove", "omarchy-remove-security-sshd"},
        {"drive-password", "omarchy-drive-password"},
        {"sudo-15", "omarchy-sudo-passwordless 15"},
        {"sudo-off", "omarchy-sudo-passwordless --disable"},
        {"firewall-status", "sudo ufw status verbose; read -rp 'Press Enter to close'"},
        {"update", "omarchy-update"},
    };
    if (!commands.contains(action))
        return;
    if (!startDetached("omarchy-launch-floating-terminal-with-presentation", {commands.value(action)}))
        emit notice(T("Could not open a terminal"), true);
}

void Backend::setFirewall(bool on) {
    runAsync("pkexec", {"ufw", on ? "enable" : "disable"}, on ? T("Firewall on") : T("Firewall off"));
}

void Backend::setCrashReports(bool on) {
    const bool current = !runProc("omarchy", {"toggle", "enabled", "crash-capture-off"}).ok;
    if (on != current)
        runAsync("omarchy", {"toggle", "crash", "capture"}, {});
}

void Backend::setBluetooth(bool on) {
    runAsync("omarchy", {"bluetooth", "power", on ? "on" : "off"}, on ? T("Bluetooth on") : T("Bluetooth off"));
}

void Backend::lockNow() { startDetached("omarchy", {"system", "lock"}); }

// Apps holding the microphone (PipeWire recording streams) and the camera
// (open /dev/video* files) right now.
QStringList Backend::micUsers() const {
    QStringList names;
    const QJsonArray outs = QJsonDocument::fromJson(runProc("pactl", {"-f", "json", "list", "source-outputs"}).out.toUtf8()).array();
    for (const auto &o : outs) {
        const QJsonObject props = o.toObject().value("properties").toObject();
        QString name = props.value("application.name").toString();
        if (name.isEmpty()) name = props.value("application.process.binary").toString();
        if (!name.isEmpty() && !names.contains(name)) names << name;
    }
    return names;
}

QStringList Backend::cameraUsers() const {
    QStringList names;
    const QDir proc("/proc");
    for (const QString &pid : proc.entryList(QDir::Dirs | QDir::NoDotAndDotDot)) {
        bool numeric = false;
        pid.toInt(&numeric);
        if (!numeric) continue;
        const QDir fds("/proc/" + pid + "/fd");
        for (const QFileInfo &fd : fds.entryInfoList(QDir::System | QDir::NoDotAndDotDot)) {
            if (fd.symLinkTarget().startsWith("/dev/video")) {
                QFile comm("/proc/" + pid + "/comm");
                if (comm.open(QIODevice::ReadOnly)) {
                    const QString name = QString::fromUtf8(comm.readAll()).trimmed();
                    if (!names.contains(name)) names << name;
                }
                break;
            }
        }
    }
    return names;
}

void Backend::clearRecentFiles() {
    const QString path = QDir::homePath() + "/.local/share/recently-used.xbel";
    const QByteArray empty = "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n"
                             "<xbel version=\"1.0\" xmlns:bookmark=\"http://www.freedesktop.org/standards/desktop-bookmarks\" "
                             "xmlns:mime=\"http://www.freedesktop.org/standards/shared-mime-info\">\n</xbel>\n";
    QString error;
    const bool ok = !QFileInfo::exists(path) || writeFileAtomically(path, empty, &error);
    emit notice(ok ? T("Recent files cleared") : error, !ok);
}

// ---- Window layouts ------------------------------------------------------------

static QString layoutsDir() {
    return qEnvironmentVariable("XDG_STATE_HOME", QDir::homePath() + "/.local/state") + "/omarchy/workspace-layouts";
}

QVariantList Backend::workspaceOverrides() const {
    QVariantList list;
    const QDir dir(layoutsDir());
    static const QRegularExpression mode(R"re(mode\s*=\s*"([a-z]+)")re");
    QStringList files = dir.entryList({"*.lua"}, QDir::Files);
    std::sort(files.begin(), files.end(), [](const QString &a, const QString &b) {
        return a.section('.', 0, 0).toInt() < b.section('.', 0, 0).toInt();
    });
    for (const QString &name : files) {
        const QString ws = name.section('.', 0, 0);
        bool numeric = false;
        ws.toInt(&numeric);
        if (!numeric) continue;
        QFile file(dir.filePath(name));
        if (!file.open(QIODevice::ReadOnly)) continue;
        list << QVariantMap{{"workspace", ws}, {"mode", mode.match(QString::fromUtf8(file.readAll())).captured(1)}};
    }
    return list;
}

void Backend::setWindowLayout(const QString &layout, bool everywhere) {
    static const QStringList allowed{"dwindle", "scrolling", "floating"};
    if (!allowed.contains(layout))
        return;
    // Omarchy's own command sets the default and keeps busy workspaces as
    // they are; "everywhere" then drops every per-workspace layout too.
    const QString script = everywhere
        ? "omarchy-hyprland-workspace-layout-default \"$1\" && rm -f \"$2\"/[0-9]*.lua && omarchy-restart-hyprctl "
          "&& omarchy-shell -q omarchy.workspaces refresh; omarchy-shell -q omarchy.dock refresh; true"
        : "omarchy-hyprland-workspace-layout-default \"$1\"";
    runAsync("bash", {"-c", script, "kerma", layout, layoutsDir()}, T("Window layout changed"));
}

void Backend::clearWorkspaceOverride(const QString &workspace) {
    bool numeric = false;
    workspace.toInt(&numeric);
    if (!numeric)
        return;
    QFile::remove(layoutsDir() + "/" + workspace + ".lua");
    runAsync("bash", {"-c", "omarchy-restart-hyprctl; omarchy-shell -q omarchy.workspaces refresh; omarchy-shell -q omarchy.dock refresh; true"},
             T("Workspace %1 now uses the common layout").arg(workspace));
}
