#include "backend.h"

#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QRegularExpression>
#include <QStandardPaths>

#include "proc.h"

static QStringList lines(const QString &text) {
    QStringList out;
    for (const QString &line : text.split('\n', Qt::SkipEmptyParts))
        if (!line.trimmed().isEmpty())
            out << line.trimmed();
    return out;
}

// ---- Keyboard layouts --------------------------------------------------------

QVariantList Backend::knownLayouts() const {
    static const QList<QPair<QString, QString>> known = {
        {"ua", "Українська"}, {"us", "Англійська (США)"}, {"gb", "Англійська (Велика Британія)"},
        {"pl", "Польська"}, {"de", "Німецька"}, {"fr", "Французька"}, {"es", "Іспанська"},
        {"it", "Італійська"}, {"pt", "Португальська"}, {"cz", "Чеська"}, {"sk", "Словацька"},
        {"hu", "Угорська"}, {"ro", "Румунська"}, {"bg", "Болгарська"}, {"by", "Білоруська"},
        {"ru", "Російська"}, {"lt", "Литовська"}, {"lv", "Латиська"}, {"ee", "Естонська"},
        {"fi", "Фінська"}, {"se", "Шведська"}, {"no", "Норвезька"}, {"dk", "Данська"},
        {"nl", "Нідерландська"}, {"tr", "Турецька"}, {"ge", "Грузинська"}, {"am", "Вірменська"},
        {"il", "Іврит"}, {"ara", "Арабська"}, {"gr", "Грецька"}, {"jp", "Японська"},
        {"kr", "Корейська"}, {"cn", "Китайська"}, {"kz", "Казахська"},
    };
    QVariantList list;
    for (const auto &[code, name] : known)
        list << QVariantMap{{"code", code}, {"name", name}};
    return list;
}

static QHash<QString, QString> readKeyValues(const QString &path) {
    QHash<QString, QString> values;
    QFile file(path);
    if (!file.open(QIODevice::ReadOnly))
        return values;
    static const QRegularExpression line(R"re(^\s*([\w]+)\s*=\s*"?([^"#]*?)"?\s*$)re");
    for (const QString &l : QString::fromUtf8(file.readAll()).split('\n')) {
        const auto m = line.match(l);
        if (m.hasMatch())
            values.insert(m.captured(1), m.captured(2));
    }
    return values;
}

QVariantList Backend::layouts() const {
    auto values = readKeyValues(m_configHome + "/omarchy/keyboard-layouts");
    if (values.value("XKBLAYOUT").isEmpty())
        values = readKeyValues("/etc/vconsole.conf");
    const QStringList codes = values.value("XKBLAYOUT", "us").split(',');
    const QStringList variants = values.value("XKBVARIANT").split(',');
    QVariantList list;
    for (int i = 0; i < codes.size(); ++i)
        if (!codes[i].trimmed().isEmpty())
            list << QVariantMap{{"code", codes[i].trimmed()}, {"variant", variants.value(i).trimmed()}};
    return list;
}

bool Backend::setLayouts(const QVariantList &layouts) {
    QStringList codes, variants;
    static const QRegularExpression valid("^[A-Za-z0-9_-]*$");
    for (const auto &value : layouts) {
        const QVariantMap l = value.toMap();
        const QString code = l.value("code").toString().trimmed();
        const QString variant = l.value("variant").toString().trimmed();
        if (code.isEmpty() || !valid.match(code).hasMatch() || !valid.match(variant).hasMatch())
            continue;
        codes << code;
        variants << variant;
    }
    if (codes.isEmpty()) {
        emit notice("Потрібна хоча б одна розкладка.", true);
        return false;
    }
    // Omarchy reads the layouts from this file (default/hypr/keyboard.lua),
    // so writing it keeps Omarchy's own handling, like non-Latin ordering.
    QString error;
    const QString content = "XKBLAYOUT=" + codes.join(',') + "\nXKBVARIANT=" + variants.join(',') + "\n";
    if (!writeFileAtomically(m_configHome + "/omarchy/keyboard-layouts", content.toUtf8(), &error)) {
        emit notice(error, true);
        return false;
    }
    hyprctl({"reload", "config-only"});
    emit notice("Розкладки збережено", false);
    bump();
    return true;
}

QString Backend::layoutSwitch() {
    for (const QString &part : option("input:kb_options").toString().split(',', Qt::SkipEmptyParts))
        if (part.startsWith("grp:"))
            return part;
    return {};
}

bool Backend::setLayoutSwitch(const QString &grp) {
    QStringList parts;
    for (const QString &part : option("input:kb_options").toString().split(',', Qt::SkipEmptyParts))
        if (!part.startsWith("grp:"))
            parts << part;
    if (!grp.isEmpty())
        parts << grp;
    return setOption("input:kb_options", parts.join(','));
}

// ---- Omarchy -----------------------------------------------------------------

QStringList Backend::themes() const { return lines(runProc("omarchy", {"theme", "list"}).out); }
QString Backend::currentTheme() const { return runProc("omarchy", {"theme", "current"}).out.trimmed(); }

void Backend::setTheme(const QString &name) {
    runAsync("omarchy", {"theme", "set", name}, QStringLiteral("Тему «%1» застосовано").arg(name));
}

QStringList Backend::fonts() const { return lines(runProc("omarchy", {"font", "list"}).out); }
QString Backend::currentFont() const { return runProc("omarchy", {"font", "current"}).out.trimmed(); }

void Backend::setFont(const QString &name) {
    runAsync("omarchy", {"font", "set", name}, QStringLiteral("Шрифт «%1» застосовано").arg(name));
}

void Backend::nextBackground() { runAsync("omarchy", {"theme", "bg", "next"}, {}); }
void Backend::openBackgroundSwitcher() { startDetached("omarchy", {"theme", "bg-switcher"}); }

bool Backend::nightlight() const {
    const QJsonObject o = QJsonDocument::fromJson(runProc("omarchy", {"toggle", "nightlight", "--status"}).out.toUtf8()).object();
    return o.value("enabled").toBool();
}

void Backend::setNightlight(bool on) {
    if (on != nightlight())
        runAsync("omarchy", {"toggle", "nightlight"}, on ? "Нічне світло увімкнено" : "Нічне світло вимкнено");
}

QVariantList Backend::powerProfiles() const {
    QVariantList list;
    static const QHash<QString, QString> names = {
        {"power-saver", "Енергозбереження"}, {"balanced", "Збалансований"}, {"performance", "Продуктивність"}};
    for (const QString &line : lines(runProc("omarchy", {"powerprofiles", "list", "--active-state"}).out)) {
        const QStringList f = line.split('\t');
        list << QVariantMap{{"name", f.value(0)}, {"title", names.value(f.value(0), f.value(0))},
                            {"active", f.value(1) == "1"}};
    }
    return list;
}

void Backend::setPowerProfile(const QString &name) {
    runAsync("omarchy", {"powerprofiles", "set", "autodetect", name}, "Профіль живлення змінено");
}

int Backend::idleSetting(const QString &key) const {
    QFile file(m_configHome + "/omarchy/shell.json");
    if (!file.open(QIODevice::ReadOnly))
        return -1;
    const QJsonValue v = QJsonDocument::fromJson(file.readAll()).object().value("idle").toObject().value(key);
    return v.isDouble() ? v.toInt() : -1;
}

bool Backend::setIdleSetting(const QString &key, int seconds) {
    static const QStringList allowed{"lock", "screensaver"};
    if (!allowed.contains(key))
        return false;
    // jq edits the one value and keeps the rest of shell.json as the user
    // wrote it, key order included.
    const QString path = m_configHome + "/omarchy/shell.json";
    const ProcResult r = runProc("jq", {"--argjson", "v", QString::number(seconds), ".idle." + key + " = $v", path});
    QString error;
    if (!r.ok || r.out.trimmed().isEmpty()) {
        emit notice(QStringLiteral("Не вдалося змінити shell.json:\n%1").arg(r.err.trimmed()), true);
        return false;
    }
    if (!writeFileAtomically(path, r.out.toUtf8(), &error)) {
        emit notice(error, true);
        return false;
    }
    bump();
    return true;
}

QVariantList Backend::languages() const {
    QVariantList list;
    for (const QString &line : lines(runProc("omarchy", {"language", "list"}).out)) {
        const QStringList f = line.split('\t');
        if (f.size() >= 2)
            list << QVariantMap{{"name", f.value(0)}, {"code", f.value(1)}, {"english", f.value(2)}};
    }
    return list;
}

QString Backend::currentLanguage() const { return runProc("omarchy", {"language"}).out.trimmed(); }

void Backend::setLanguage(const QString &code) {
    runAsync("omarchy", {"language", code}, "Мову Omarchy змінено");
}

QString Backend::workspaceLayout() const {
    return runProc("omarchy", {"hyprland", "workspace", "layout", "default"}).out.trimmed();
}

void Backend::setWorkspaceLayout(const QString &layout) {
    runAsync("omarchy", {"hyprland", "workspace", "layout", "default", layout}, "Типовий макет вікон змінено");
}

void Backend::runUpdate() {
    if (!startDetached("omarchy-launch-floating-terminal-with-presentation", {"omarchy-update"}))
        emit notice("Не вдалося відкрити термінал для оновлення", true);
}

void Backend::omarchyToggle(const QString &name) {
    static const QHash<QString, QStringList> toggles = {
        {"dnd", {"toggle", "notification", "silencing"}},
        {"idle", {"toggle", "idle"}},
        {"gaps", {"hyprland", "window", "gaps", "toggle"}},
        {"bar", {"toggle", "bar"}},
        {"touchpad", {"toggle", "touchpad"}},
    };
    if (toggles.contains(name))
        runAsync("omarchy", toggles.value(name), {});
}

QString Backend::systemInfo() const {
    const QString version = runProc("omarchy", {"version"}).out.trimmed();
    QString kernel = runProc("uname", {"-r"}).out.trimmed();
    QString host = runProc("uname", {"-n"}).out.trimmed();
    return QStringLiteral("Omarchy %1 · ядро %2 · %3").arg(version, kernel, host);
}

// ---- Sound -------------------------------------------------------------------

QVariantList Backend::audioDevices(const QString &kind) const {
    const bool sink = kind == "sink";
    const QString def = runProc("pactl", {sink ? "get-default-sink" : "get-default-source"}).out.trimmed();
    const QJsonArray all = QJsonDocument::fromJson(
        runProc("pactl", {"-f", "json", "list", sink ? "sinks" : "sources"}).out.toUtf8()).array();
    QVariantList list;
    for (const auto &value : all) {
        const QJsonObject d = value.toObject();
        const QString name = d.value("name").toString();
        // Monitors of outputs are not microphones.
        if (!sink && name.endsWith(".monitor"))
            continue;
        int volume = 0;
        const QJsonObject channels = d.value("volume").toObject();
        if (!channels.isEmpty())
            volume = channels.begin().value().toObject().value("value_percent").toString().remove('%').toInt();
        list << QVariantMap{{"name", name}, {"title", d.value("description").toString()},
                            {"volume", volume}, {"mute", d.value("mute").toBool()}, {"default", name == def}};
    }
    return list;
}

void Backend::setDefaultAudio(const QString &kind, const QString &name) {
    runProc("pactl", {kind == "sink" ? "set-default-sink" : "set-default-source", name});
    bump();
}

void Backend::setAudioVolume(const QString &kind, const QString &name, int percent) {
    runProc("pactl", {kind == "sink" ? "set-sink-volume" : "set-source-volume", name, QString::number(percent) + "%"});
}

void Backend::setAudioMute(const QString &kind, const QString &name, bool mute) {
    runProc("pactl", {kind == "sink" ? "set-sink-mute" : "set-source-mute", name, mute ? "1" : "0"});
    bump();
}
