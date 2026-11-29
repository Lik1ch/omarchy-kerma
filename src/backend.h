#pragma once

#include <QHash>
#include <QJsonObject>
#include <QObject>
#include <QProcess>
#include <QVariant>

#include "store.h"

// Everything the window reads and changes. Hyprland settings go through the
// Store, which writes ~/.config/hypr/kerma.lua; Omarchy's own settings
// (theme, font, idle, power) go through the omarchy commands that own them.
class Backend : public QObject {
    Q_OBJECT
    Q_PROPERTY(int revision READ revision NOTIFY changed)
    Q_PROPERTY(bool busy READ busy NOTIFY busyChanged)
    Q_PROPERTY(bool hyprland READ hyprland CONSTANT)
    Q_PROPERTY(QString luaPath READ luaPath CONSTANT)

public:
    explicit Backend(const QString &configHome = {}, QObject *parent = nullptr);

    int revision() const { return m_revision; }
    bool busy() const { return m_busy; }
    bool hyprland() const { return m_hyprland; }
    QString luaPath() const { return m_store.luaPath(); }

    // Key bindings
    Q_INVOKABLE QVariantList bindings();
    Q_INVOKABLE QString comboFromEvent(int key, int modifiers, quint32 scanCode) const;
    Q_INVOKABLE QString prettyKeys(const QString &keys) const;
    Q_INVOKABLE QVariantMap bindingFor(const QString &keys);
    Q_INVOKABLE bool moveBinding(const QVariantMap &binding, const QString &newKeys);
    Q_INVOKABLE bool disableBinding(const QVariantMap &binding);
    Q_INVOKABLE bool addBinding(const QString &keys, const QString &description, const QString &command);
    Q_INVOKABLE bool resetBinding(const QVariantMap &binding);
    Q_INVOKABLE int overrideCount() const;
    Q_INVOKABLE bool resetAllBindings();

    // Hyprland options
    Q_INVOKABLE QVariant option(const QString &name);
    Q_INVOKABLE bool isOverridden(const QString &name) const;
    Q_INVOKABLE void previewOption(const QString &name, const QVariant &value);
    Q_INVOKABLE bool setOption(const QString &name, const QVariant &value);
    Q_INVOKABLE bool resetOption(const QString &name);

    // Monitors
    Q_INVOKABLE QVariantList monitors();
    Q_INVOKABLE bool previewMonitors(const QVariantList &configs);
    Q_INVOKABLE bool keepMonitors(const QVariantList &configs);
    Q_INVOKABLE void revertMonitors();
    Q_INVOKABLE bool resetMonitors();
    Q_INVOKABLE bool hasMonitorOverrides() const { return !m_store.monitors().isEmpty(); }

    // Keyboard layouts
    Q_INVOKABLE QVariantList knownLayouts() const;
    Q_INVOKABLE QVariantList layouts() const;
    Q_INVOKABLE bool setLayouts(const QVariantList &layouts);
    Q_INVOKABLE QString layoutSwitch();
    Q_INVOKABLE bool setLayoutSwitch(const QString &option);

    // Omarchy
    Q_INVOKABLE QStringList themes() const;
    Q_INVOKABLE QString currentTheme() const;
    Q_INVOKABLE void setTheme(const QString &name);
    Q_INVOKABLE QStringList fonts() const;
    Q_INVOKABLE QString currentFont() const;
    Q_INVOKABLE void setFont(const QString &name);
    Q_INVOKABLE void nextBackground();
    Q_INVOKABLE void openBackgroundSwitcher();
    Q_INVOKABLE bool nightlight() const;
    Q_INVOKABLE void setNightlight(bool on);
    Q_INVOKABLE QVariantList powerProfiles() const;
    Q_INVOKABLE void setPowerProfile(const QString &name);
    Q_INVOKABLE int idleSetting(const QString &key) const;
    Q_INVOKABLE bool setIdleSetting(const QString &key, int seconds);
    Q_INVOKABLE QVariantList languages() const;
    Q_INVOKABLE QString currentLanguage() const;
    Q_INVOKABLE void setLanguage(const QString &code);
    Q_INVOKABLE QString workspaceLayout() const;
    Q_INVOKABLE void setWorkspaceLayout(const QString &layout);
    Q_INVOKABLE void runUpdate();
    Q_INVOKABLE void omarchyToggle(const QString &name);
    Q_INVOKABLE QString systemInfo() const;

    // Sound
    Q_INVOKABLE QVariantList audioDevices(const QString &kind) const;
    Q_INVOKABLE void setDefaultAudio(const QString &kind, const QString &name);
    Q_INVOKABLE void setAudioVolume(const QString &kind, const QString &name, int percent);
    Q_INVOKABLE void setAudioMute(const QString &kind, const QString &name, bool mute);

    // Window layouts
    Q_INVOKABLE QVariantList workspaceOverrides() const;
    Q_INVOKABLE void setWindowLayout(const QString &layout, bool everywhere);
    Q_INVOKABLE void clearWorkspaceOverride(const QString &workspace);
    Q_INVOKABLE QStringList layoutCycleModes();
    Q_INVOKABLE bool setLayoutCycleModes(const QStringList &modes);

    // Security and privacy
    Q_INVOKABLE QVariantMap securityStatus() const;
    Q_INVOKABLE QVariantList fingers() const;
    Q_INVOKABLE void changePassword(const QString &current, const QString &next);
    Q_INVOKABLE void enrollFinger(const QString &finger);
    Q_INVOKABLE void cancelEnroll();
    Q_INVOKABLE void deleteFinger(const QString &finger);
    Q_INVOKABLE void runInTerminal(const QString &action);
    Q_INVOKABLE void setFirewall(bool on);
    Q_INVOKABLE void setCrashReports(bool on);
    Q_INVOKABLE void setBluetooth(bool on);
    Q_INVOKABLE void lockNow();
    Q_INVOKABLE QStringList micUsers() const;
    Q_INVOKABLE QStringList cameraUsers() const;
    Q_INVOKABLE void clearRecentFiles();

    Q_INVOKABLE void openFile(const QString &path);
    Q_INVOKABLE void refresh() { bump(); }

    // The language binding descriptions are shown in, from the Translator.
    void setUiLanguage(const QString &code);

signals:
    void changed();
    void busyChanged();
    void notice(const QString &text, bool error);
    void passwordResult(bool ok, const QString &message);
    void enrollProgress(const QString &text, int passed);
    void enrollFinished(bool ok, const QString &message);

private:
    // Saves the store, makes sure Hyprland loads it, reloads, and undoes the
    // write if Hyprland reports a new config error.
    bool apply(const QJsonObject &previous, const QString &success);
    void bump();
    void runAsync(const QString &program, const QStringList &args, const QString &success);
    QString hyprctl(const QStringList &args) const;
    QString translateDescription(const QString &english);
    QString sourceLabel(const QString &path) const;

    QString m_configHome;
    Store m_store;
    bool m_hyprland = false;
    bool m_busy = false;
    int m_revision = 0;
    QHash<QString, QString> m_descriptions;
    bool m_descriptionsLoaded = false;
    QString m_uiLanguage = "en";
    QVariantList m_monitorSnapshot;
    QProcess *m_passwd = nullptr;
    QProcess *m_enroll = nullptr;
};
