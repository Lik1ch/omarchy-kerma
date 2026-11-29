#pragma once

#include <QJsonArray>
#include <QJsonObject>
#include <QString>

// Keeps Kerma's own settings in a JSON file and turns them into a Lua module
// that Hyprland loads after every other part of the user's config, so the
// values set here win without touching the hand-written files.
class Store {
public:
    Store(const QString &settingsPath, const QString &luaPath, const QString &hyprlandLua);

    QJsonObject options() const { return m_data.value("options").toObject(); }
    QJsonObject monitors() const { return m_data.value("monitors").toObject(); }
    QJsonArray bindings() const { return m_data.value("bindings").toArray(); }

    void setOptions(const QJsonObject &value) { m_data["options"] = value; }
    void setMonitors(const QJsonObject &value) { m_data["monitors"] = value; }
    void setBindings(const QJsonArray &value) { m_data["bindings"] = value; }

    QJsonObject data() const { return m_data; }
    void setData(const QJsonObject &data) { m_data = data; }

    void load();
    // Writes the settings and the Lua module side by side, each atomically.
    bool save(QString *error);
    // Adds the require line to hyprland.lua once, after a backup.
    bool ensureRequired(QString *error);
    bool isRequired() const;

    QString luaPath() const { return m_luaPath; }
    QString generateLua() const;

    static QString luaString(const QString &value);
    static QString shellQuote(const QString &value);
    static QString luaValue(const QJsonValue &value);
    static QString luaTable(const QJsonObject &nested, int indent = 1);

private:
    QString m_settingsPath;
    QString m_luaPath;
    QString m_hyprlandLua;
    QJsonObject m_data;
};

bool writeFileAtomically(const QString &path, const QByteArray &content, QString *error);
