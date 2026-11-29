#pragma once

#include <QFileSystemWatcher>
#include <QHash>
#include <QJsonValue>
#include <QLocale>
#include <QTimer>
#include <QTranslator>

// Follows the language picked under Omarchy's Setup > Language, live, unless
// a language is chosen in Kerma itself (~/.config/kerma/language). Catalogs
// are flat JSON objects from English source text to translation, one per
// Omarchy language code (i18n/uk.json, i18n/pt-BR.json), so QML keeps plain
// qsTr("Save") and C++ keeps T("Save").
class Translator : public QTranslator {
    Q_OBJECT
    Q_PROPERTY(QString language READ language NOTIFY changed)
    Q_PROPERTY(QString override READ override NOTIFY changed)

public:
    explicit Translator(const QString &languageFile = {}, const QString &overrideFile = {},
                        const QString &catalogDirectory = ":/i18n", QObject *parent = nullptr);

    QString language() const { return m_language; }
    QString override() const { return readLanguage(m_overrideFile, {}); }
    bool isEmpty() const override { return m_strings.isEmpty(); }
    QString translate(const char *context, const char *sourceText, const char *disambiguation = nullptr,
                      int n = -1) const override;

    // Empty follows Omarchy again.
    Q_INVOKABLE bool setOverride(const QString &code);

    static QString readLanguage(const QString &path, const QString &fallback = "en");
    static QString pluralCategory(const QString &language, long long count);
    static QLocale formatLocale(const QString &language);

signals:
    void changed();

private:
    void reload();

    QString m_languageFile;
    QString m_overrideFile;
    QString m_catalogDirectory;
    QString m_language;
    QString m_overrideSeen;
    QHash<QString, QJsonValue> m_strings;
    QFileSystemWatcher m_watcher;
    QTimer m_debounce;
};
