#include <QFile>
#include <QJsonArray>
#include <QJsonObject>
#include <QProcess>
#include <QTemporaryDir>
#include <QtTest>

#include "keys.h"
#include "store.h"
#include "translator.h"
#include "i18n.h"
#include <QDir>
#include <QJsonDocument>

class KermaTests : public QObject {
    Q_OBJECT

private slots:
    void normalizesKeys() {
        QCOMPARE(Keys::normalize("SUPER SHIFT + f"), QString("SUPER + SHIFT + F"));
        QCOMPARE(Keys::normalize("shift + super + RETURN"), QString("SUPER + SHIFT + RETURN"));
        QCOMPARE(Keys::normalize("SUPER + code:10"), QString("SUPER + code:10"));
        QCOMPARE(Keys::normalize("switch:on:Lid Switch"), QString("switch:on:Lid Switch"));
        QCOMPARE(Keys::normalize("XF86AudioRaiseVolume"), QString("XF86AudioRaiseVolume"));
    }

    void prettyKeys() {
        QCOMPARE(Keys::pretty("SUPER + SHIFT + RETURN"), QString("Super + Shift + Enter"));
        QCOMPARE(Keys::pretty("SUPER + code:10"), QString("Super + 1"));
        QCOMPARE(Keys::pretty("SUPER + SLASH"), QString("Super + /"));
    }

    // A press made on the Ukrainian layout still names the US key.
    void comboUsesPhysicalKey() {
        const int cyrillicKa = 0x043a;
        QCOMPARE(Keys::combo(cyrillicKa, Qt::MetaModifier | Qt::ShiftModifier, 45), QString("SUPER + SHIFT + K"));
        QCOMPARE(Keys::combo(Qt::Key_Return, Qt::MetaModifier, 36), QString("SUPER + RETURN"));
        QCOMPARE(Keys::combo(Qt::Key_Shift, Qt::ShiftModifier, 50), QString());
    }

    void generatesValidLua() {
        QTemporaryDir dir;
        Store store(dir.filePath("settings.json"), dir.filePath("kerma.lua"), dir.filePath("hyprland.lua"));
        store.setOptions(QJsonObject{{"general:gaps_in", 8}, {"decoration:blur:enabled", false},
                                     {"decoration:rounding", 4}, {"input:touchpad:tap_to_click", true},
                                     {"decoration:active_opacity", 0.95}, {"input:kb_options", "grp:alts_toggle"}});
        store.setMonitors(QJsonObject{
            {"desc:Test \"Monitor\"", QJsonObject{{"mode", "1920x1080@60.00"}, {"position", "0x0"}, {"scale", 1.25}, {"transform", 1}}},
            {"HDMI-A-1", QJsonObject{{"disabled", true}}}});
        store.setBindings(QJsonArray{
            QJsonObject{{"type", "move"}, {"from", "SUPER + W"}, {"to", "SUPER + K"}, {"description", "Close window"},
                        {"kind", "lua"}, {"arg", "hl.dsp.window.close()"}, {"options", ""}},
            QJsonObject{{"type", "move"}, {"from", "SUPER + RETURN"}, {"to", "SUPER + T"}, {"description", "Terminal"},
                        {"kind", "exec"}, {"arg", "omarchy-launch-terminal"}, {"options", "{ repeating = true }"}},
            QJsonObject{{"type", "disable"}, {"keys", "SUPER + SHIFT + B"}},
            QJsonObject{{"type", "add"}, {"keys", "SUPER + SHIFT + T"}, {"description", "Телеграм"}, {"command", "uwsm-app -- telegram-desktop"}}});

        const QString lua = store.generateLua();
        QVERIFY(lua.contains("hl.config({ general = { gaps_in = 8 } })"));
        QVERIFY(lua.contains("blur = { enabled = false }"));
        QVERIFY(lua.contains("tap_to_click = true"));
        QVERIFY(lua.contains("active_opacity = 0.95"));
        QVERIFY(lua.contains("output = \"desc:Test \\\"Monitor\\\"\""));
        QVERIFY(lua.contains("transform = 1"));
        QVERIFY(lua.contains("hl.monitor({ output = \"HDMI-A-1\", disabled = true })"));
        QVERIFY(lua.contains("hl.unbind(\"SUPER + W\")\no.rebind(\"SUPER + K\", \"Close window\", hl.dsp.window.close())"));
        QVERIFY(lua.contains("o.rebind(\"SUPER + T\", \"Terminal\", \"omarchy-launch-terminal\", { repeating = true })"));
        QVERIFY(lua.contains("hl.unbind(\"SUPER + SHIFT + B\")"));

        QVERIFY(store.save(nullptr));
        QProcess luac;
        luac.start("luac", {"-p", dir.filePath("kerma.lua")});
        QVERIFY(luac.waitForFinished());
        QCOMPARE(QString::fromUtf8(luac.readAllStandardError()), QString());
        QCOMPARE(luac.exitCode(), 0);
    }

    void addsRequireOnceWithBackup() {
        QTemporaryDir dir;
        QFile main(dir.filePath("hyprland.lua"));
        QVERIFY(main.open(QIODevice::WriteOnly));
        main.write("require(\"hypr.bindings\")");
        main.close();
        Store store(dir.filePath("settings.json"), dir.filePath("kerma.lua"), dir.filePath("hyprland.lua"));
        QVERIFY(!store.isRequired());
        QVERIFY(store.ensureRequired(nullptr));
        QVERIFY(store.isRequired());
        QVERIFY(store.ensureRequired(nullptr));
        QVERIFY(main.open(QIODevice::ReadOnly));
        const QString text = QString::fromUtf8(main.readAll());
        QCOMPARE(text.count("require(\"hypr.kerma\")"), 1);
        QVERIFY(text.startsWith("require(\"hypr.bindings\")\n"));
        QCOMPARE(QDir(dir.path()).entryList({"hyprland.lua.bak.*"}).size(), 1);
    }

    // The app follows the Omarchy language, a choice in Kerma wins over it,
    // and a string missing from a catalog shows in English.
    void followsLanguageAndOverride() {
        QTemporaryDir dir;
        QFile language(dir.filePath("language"));
        QVERIFY(language.open(QIODevice::WriteOnly));
        language.write("de\n");
        language.close();
        Translator translator(dir.filePath("language"), dir.filePath("override"));
        QCoreApplication::installTranslator(&translator);
        QCOMPARE(translator.language(), QString("de"));
        QCOMPARE(T("Key bindings"), QString("Tastenkürzel"));
        QCOMPARE(T("Not a string in any catalog"), QString("Not a string in any catalog"));
        QVERIFY(translator.setOverride("uk"));
        QCOMPARE(translator.language(), QString("uk"));
        QCOMPARE(T("Key bindings"), QString("Комбінації клавіш"));
        QVERIFY(translator.setOverride(""));
        QCOMPARE(translator.language(), QString("de"));
        QCoreApplication::removeTranslator(&translator);
    }

    // Every catalog covers every string with the same %N placeholders.
    void catalogsAreComplete() {
        QFile keysFile(QFINDTESTDATA("../tools/i18n-keys.json"));
        QVERIFY(keysFile.open(QIODevice::ReadOnly));
        const QJsonArray keys = QJsonDocument::fromJson(keysFile.readAll()).array();
        QVERIFY(keys.size() > 300);
        const QStringList catalogs = QDir(":/i18n").entryList({"*.json"});
        QVERIFY(catalogs.size() >= 49);
        static const QRegularExpression placeholder("%\\d");
        for (const QString &name : catalogs) {
            QFile file(":/i18n/" + name);
            QVERIFY(file.open(QIODevice::ReadOnly));
            const QJsonObject catalog = QJsonDocument::fromJson(file.readAll()).object();
            for (const auto &key : keys) {
                const QString english = key.toString();
                const QString text = catalog.value(english).toString();
                QVERIFY2(!text.isEmpty(), qPrintable(name + ": " + english));
                QCOMPARE(text.count(placeholder), english.count(placeholder));
            }
        }
    }
};

QTEST_MAIN(KermaTests)
#include "kerma_tests.moc"
