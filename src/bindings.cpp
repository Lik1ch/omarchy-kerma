#include "backend.h"

#include <QCoreApplication>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QRegularExpression>

#include "i18n.h"
#include "keys.h"
#include "proc.h"

QString Backend::comboFromEvent(int key, int modifiers, quint32 scanCode) const {
    return Keys::combo(key, modifiers, scanCode);
}

QString Backend::prettyKeys(const QString &keys) const {
    return Keys::pretty(keys);
}

// Bindings describe themselves in English. Omarchy ships a Ukrainian catalog
// for its own; one with a number in it ("Switch to workspace 3") matches its
// pattern ("Switch to workspace %1"). Anything else shows as written.
void Backend::setUiLanguage(const QString &code) {
    if (code == m_uiLanguage)
        return;
    m_uiLanguage = code;
    m_descriptions.clear();
    m_descriptionsLoaded = false;
    bump();
}

// Bindings describe themselves in English. Omarchy ships a catalog per
// language for its own (default/i18n/<code>/keybindings.json); one with a
// number in it ("Switch to workspace 3") matches its pattern ("Switch to
// workspace %1"). Anything else shows as written.
QString Backend::translateDescription(const QString &english) {
    if (!m_descriptionsLoaded) {
        m_descriptionsLoaded = true;
        const QString root = qEnvironmentVariable("OMARCHY_PATH", "/usr/share/omarchy");
        for (const QString &code : {m_uiLanguage.section('-', 0, 0), m_uiLanguage}) {
            QFile file(root + "/default/i18n/" + code + "/keybindings.json");
            if (!file.open(QIODevice::ReadOnly))
                continue;
            const QJsonObject o = QJsonDocument::fromJson(file.readAll()).object();
            for (auto it = o.begin(); it != o.end(); ++it)
                if (it.value().isString() && !it.value().toString().isEmpty())
                    m_descriptions.insert(it.key(), it.value().toString());
        }
        // A few common ones from personal configs that the catalog lacks.
        for (const char *own : {"Universal copy", "Universal paste", "Universal cut", "Select all"})
            if (!m_descriptions.contains(own) && T(own) != QLatin1String(own))
                m_descriptions.insert(own, T(own));
    }
    if (english.isEmpty())
        return {};
    if (m_descriptions.contains(english))
        return m_descriptions.value(english);

    static const QRegularExpression number("(?<![%0-9])[0-9]+");
    QStringList numbers;
    QString pattern = english;
    auto it = number.globalMatch(english);
    while (it.hasNext())
        numbers << it.next().captured(0);
    if (numbers.isEmpty())
        return english;
    for (int i = 0; i < numbers.size(); ++i)
        pattern.replace(number.match(pattern).capturedStart(), numbers[i].size(), "%" + QString::number(i + 1));
    if (!m_descriptions.contains(pattern))
        return english;
    QString shown = m_descriptions.value(pattern);
    for (int i = 0; i < numbers.size(); ++i)
        shown.replace("%" + QString::number(i + 1), numbers[i]);
    return shown;
}

QString Backend::sourceLabel(const QString &path) const {
    static const QHash<QString, QString> groups = {
        {"applications.lua", "Apps"}, {"clipboard.lua", "Clipboard"},
        {"dictation.lua", "Dictation"}, {"input-method.lua", "Input method"},
        {"media.lua", "Sound, brightness and media"}, {"tiling.lua", "Windows and workspaces"},
        {"utilities.lua", "Menus and utilities"}, {"jis.lua", "JIS keyboard"},
    };
    if (path == m_store.luaPath())
        return T("Changed in Kerma");
    if (path == m_configHome + "/hypr/bindings.lua")
        return T("Your bindings.lua");
    const QString name = QFileInfo(path).fileName();
    if (path.contains("/default/hypr/") && groups.contains(name))
        return Tr(groups.value(name));
    QString shown = path;
    shown.replace(QDir::homePath(), "~");
    return shown;
}

QVariantList Backend::bindings() {
    QVariantList list;
    QFile script(":/scan.lua");
    if (!script.open(QIODevice::ReadOnly))
        return list;
    const ProcResult result =
        runProc("lua", {"-E", "-", m_configHome + "/hypr/hyprland.lua"}, 10000, script.readAll());
    if (result.out.isEmpty()) {
        emit notice(T("Could not read the key bindings:\n%1").arg(result.err.trimmed()), true);
        return list;
    }

    for (const QString &line : result.out.split('\n', Qt::SkipEmptyParts)) {
        const QJsonObject b = QJsonDocument::fromJson(line.toUtf8()).object();
        if (b.isEmpty())
            continue;
        QVariantMap m = b.toVariantMap();
        const QString keys = Keys::normalize(b.value("keys").toString());
        m["keys"] = keys;
        m["pretty"] = Keys::pretty(keys);
        m["english"] = b.value("description").toString();
        m["title"] = translateDescription(b.value("description").toString());
        const QString source = b.value("source").toString();
        m["group"] = sourceLabel(source);
        // A stable id to sort groups by, whatever the language.
        m["groupId"] = source == m_store.luaPath() ? "ours"
                     : source == m_configHome + "/hypr/bindings.lua" ? "user"
                     : source.contains("/default/hypr/") ? "omarchy" : "other";
        // Switches (the laptop lid) and mouse buttons aren't keys to press.
        m["editable"] = b.value("kind").toString() != "func" && !keys.startsWith("switch:", Qt::CaseInsensitive) &&
                        !keys.contains("mouse", Qt::CaseInsensitive);
        m["ours"] = b.value("source").toString() == m_store.luaPath();
        m["disabled"] = false;
        list << m;
    }

    // Bindings switched off here stay listed, so they can be switched back on.
    for (const auto &entry : m_store.bindings()) {
        const QJsonObject e = entry.toObject();
        if (e.value("type").toString() != "disable")
            continue;
        QVariantMap m;
        const QString keys = Keys::normalize(e.value("keys").toString());
        m["keys"] = keys;
        m["pretty"] = Keys::pretty(keys);
        m["english"] = e.value("description").toString();
        m["title"] = translateDescription(e.value("description").toString());
        m["group"] = T("Switched off");
        m["groupId"] = "disabled";
        m["editable"] = false;
        m["ours"] = true;
        m["disabled"] = true;
        list << m;
    }
    if (!result.err.trimmed().isEmpty())
        emit notice(T("The config was only partly read:\n%1").arg(result.err.trimmed()), true);
    return list;
}

QVariantMap Backend::bindingFor(const QString &keys) {
    const QString wanted = Keys::normalize(keys);
    for (const auto &b : bindings()) {
        const QVariantMap m = b.toMap();
        if (!m.value("disabled").toBool() && m.value("keys").toString().compare(wanted, Qt::CaseInsensitive) == 0)
            return m;
    }
    return {};
}

int Backend::overrideCount() const {
    return m_store.bindings().size();
}

bool Backend::moveBinding(const QVariantMap &binding, const QString &newKeys) {
    const QString from = binding.value("keys").toString();
    const QString to = Keys::normalize(newKeys);
    if (to.isEmpty() || to.compare(from, Qt::CaseInsensitive) == 0)
        return true;
    if (!binding.value("editable").toBool()) {
        emit notice(T("This action is a Lua function, so it can only be switched off, not moved to other keys."), true);
        return false;
    }

    const QJsonObject previous = m_store.data();
    QJsonArray binds = m_store.bindings();

    // A binding already set here is edited in place instead of stacking a
    // second override on top of it.
    if (binding.value("ours").toBool()) {
        for (int i = binds.size() - 1; i >= 0; --i) {
            QJsonObject e = binds[i].toObject();
            const QString type = e.value("type").toString();
            if (type == "move" && Keys::normalize(e.value("to").toString()) == from) {
                e["to"] = to;
                binds[i] = e;
                m_store.setBindings(binds);
                return apply(previous, T("Now it is %1").arg(Keys::pretty(to)));
            }
            if (type == "add" && Keys::normalize(e.value("keys").toString()) == from) {
                e["keys"] = to;
                binds[i] = e;
                m_store.setBindings(binds);
                return apply(previous, T("Now it is %1").arg(Keys::pretty(to)));
            }
        }
    }

    QJsonObject entry{
        {"type", "move"},
        {"from", from},
        {"to", to},
        {"description", binding.value("english").toString()},
        {"kind", binding.value("kind").toString()},
        {"arg", binding.value("arg").toString()},
        {"options", binding.value("options").toString()},
    };
    binds.append(entry);
    m_store.setBindings(binds);
    return apply(previous, T("Now it is %1").arg(Keys::pretty(to)));
}

bool Backend::disableBinding(const QVariantMap &binding) {
    const QString keys = binding.value("keys").toString();
    const QJsonObject previous = m_store.data();
    QJsonArray binds = m_store.bindings();

    // Switching off one of our own additions just removes it.
    if (binding.value("ours").toBool()) {
        for (int i = binds.size() - 1; i >= 0; --i) {
            const QJsonObject e = binds[i].toObject();
            if (e.value("type").toString() == "add" && Keys::normalize(e.value("keys").toString()) == keys) {
                binds.removeAt(i);
                m_store.setBindings(binds);
                return apply(previous, T("Binding removed"));
            }
        }
    }
    binds.append(QJsonObject{{"type", "disable"}, {"keys", keys}, {"description", binding.value("english").toString()}});
    m_store.setBindings(binds);
    return apply(previous, T("%1 switched off").arg(Keys::pretty(keys)));
}

bool Backend::addBinding(const QString &keys, const QString &description, const QString &command) {
    const QString normalized = Keys::normalize(keys);
    if (normalized.isEmpty() || command.trimmed().isEmpty()) {
        emit notice(T("Both a key combination and a command are needed."), true);
        return false;
    }
    const QJsonObject previous = m_store.data();
    QJsonArray binds = m_store.bindings();
    binds.append(QJsonObject{{"type", "add"}, {"keys", normalized},
                             {"description", description.trimmed()}, {"command", command.trimmed()}});
    m_store.setBindings(binds);
    return apply(previous, T("Added %1").arg(Keys::pretty(normalized)));
}

bool Backend::resetBinding(const QVariantMap &binding) {
    const QString keys = binding.value("keys").toString();
    const QJsonObject previous = m_store.data();
    QJsonArray binds = m_store.bindings();
    bool removed = false;
    for (int i = binds.size() - 1; i >= 0; --i) {
        const QJsonObject e = binds[i].toObject();
        const QString type = e.value("type").toString();
        const QString target = Keys::normalize(type == "move" ? e.value("to").toString() : e.value("keys").toString());
        if (target == keys) {
            binds.removeAt(i);
            removed = true;
            break;
        }
    }
    if (!removed)
        return true;
    m_store.setBindings(binds);
    return apply(previous, T("Restored"));
}

bool Backend::resetAllBindings() {
    const QJsonObject previous = m_store.data();
    m_store.setBindings({});
    return apply(previous, T("All bindings handed back to your files and Omarchy's defaults"));
}

// Omarchy binds Super + L (and Super + Alt + L back) to cycle the current
// workspace through all three layouts. Kerma can narrow that to a chosen set
// by pointing those keys at `kerma cycle-layout`, which reads the set from
// settings.json, or switch the keys off when fewer than two are chosen.
static const QStringList kAllLayouts{"dwindle", "scrolling", "floating"};

QStringList Backend::layoutCycleModes() {
    bool enabled = false;
    for (const auto &value : bindings()) {
        const QVariantMap b = value.toMap();
        if (b.value("english").toString().startsWith("Cycle workspace layout") && !b.value("disabled").toBool())
            enabled = true;
    }
    if (!enabled)
        return {};
    const QJsonValue stored = m_store.data().value("layoutCycle");
    if (!stored.isArray())
        return kAllLayouts;
    QStringList modes;
    for (const auto &m : stored.toArray()) modes << m.toString();
    return modes;
}

bool Backend::setLayoutCycleModes(const QStringList &chosen) {
    // Keep Omarchy's order, whatever order the boxes were ticked in.
    QStringList modes;
    for (const auto &m : kAllLayouts)
        if (chosen.contains(m)) modes << m;

    // Whichever keys the two bindings are on now, Omarchy's or the user's.
    QString forward = "SUPER + L", back = "SUPER + ALT + L";
    for (const auto &value : bindings()) {
        const QVariantMap b = value.toMap();
        const QString english = b.value("english").toString();
        if (english == "Cycle workspace layout") forward = b.value("keys").toString();
        if (english == "Cycle workspace layout back") back = b.value("keys").toString();
    }

    const QJsonObject previous = m_store.data();
    QJsonArray binds;
    for (const auto &entry : m_store.bindings()) {
        const QJsonObject e = entry.toObject();
        const QString keys = Keys::normalize(e.value("type").toString() == "move" ? e.value("to").toString()
                                                                                  : e.value("keys").toString());
        const bool ours = (e.value("type").toString() == "add" || e.value("type").toString() == "disable") &&
                          (keys == forward || keys == back) &&
                          e.value("description").toString().startsWith("Cycle workspace layout");
        if (!ours)
            binds.append(e);
    }

    if (modes.size() < 2) {
        binds.append(QJsonObject{{"type", "disable"}, {"keys", forward}, {"description", "Cycle workspace layout"}});
        binds.append(QJsonObject{{"type", "disable"}, {"keys", back}, {"description", "Cycle workspace layout back"}});
    } else if (modes != kAllLayouts) {
        const QString program = Store::shellQuote(QCoreApplication::applicationFilePath());
        binds.append(QJsonObject{{"type", "add"}, {"keys", forward}, {"description", "Cycle workspace layout"},
                                 {"command", program + " cycle-layout"}});
        binds.append(QJsonObject{{"type", "add"}, {"keys", back}, {"description", "Cycle workspace layout back"},
                                 {"command", program + " cycle-layout back"}});
    }
    m_store.setBindings(binds);
    QJsonObject data = m_store.data();
    data["layoutCycle"] = QJsonArray::fromStringList(modes);
    m_store.setData(data);

    QString message;
    if (modes.size() < 2)
        message = T("Super + L no longer switches the layout");
    else {
        QStringList names;
        for (const auto &m : modes)
            names << (m == "dwindle" ? T("tiling") : m == "scrolling" ? T("scrolling") : T("free windows"));
        message = T("Super + L switches: %1").arg(names.join(" ↔ "));
    }
    return apply(previous, message);
}
