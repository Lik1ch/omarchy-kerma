// kerma — Omarchy settings in Ukrainian: key bindings, displays, look and feel,
// keyboard and mouse, sound, and system, in one window.

#include <QGuiApplication>
#include <QIcon>
#include <QLocale>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QQuickWindow>
#include <QTimer>
#include <QUrl>

#include "backend.h"
#include "theme.h"
#include "translator.h"

#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonValue>
#include <cstdio>
#include <unistd.h>
#include <vector>
#include <QDir>
#include <QFile>
#include <QJsonObject>

// Commands that need no window, for scripts and agents. Each exits 0 or 1
// and writes errors to stderr.
static int runCommand(const QStringList &args) {
    Translator translator;
    QCoreApplication::installTranslator(&translator);
    Backend backend;
    backend.setUiLanguage(translator.language());
    int failures = 0;
    QObject::connect(&backend, &Backend::notice, [&](const QString &text, bool error) {
        std::fprintf(error ? stderr : stdout, "%s\n", qPrintable(text));
        if (error) ++failures;
    });
    const QString command = args.value(0);
    auto parse = [](const QString &text) -> QVariant {
        if (text == "true") return true;
        if (text == "false") return false;
        bool ok = false;
        const int i = text.toInt(&ok);
        if (ok) return i;
        const double d = text.toDouble(&ok);
        if (ok) return d;
        return text;
    };
    if (command == "get" && args.size() == 2) {
        std::printf("%s\n", qPrintable(backend.option(args[1]).toString()));
        return 0;
    }
    if (command == "set" && args.size() == 3)
        return backend.setOption(args[1], parse(args[2])) ? 0 : 1;
    if (command == "reset" && args.size() == 2)
        return backend.resetOption(args[1]) ? 0 : 1;
    if (command == "layout-cycle") {
        if (args.size() == 1) {
            std::printf("%s\n", qPrintable(backend.layoutCycleModes().join(' ')));
            return 0;
        }
        return backend.setLayoutCycleModes(args.mid(1)) ? 0 : 1;
    }
    if (command == "bindings") {
        const QJsonArray list = QJsonArray::fromVariantList(backend.bindings());
        std::printf("%s\n", QJsonDocument(list).toJson(QJsonDocument::Indented).constData());
        return failures ? 1 : 0;
    }
    std::fprintf(stderr,
                 "Usage:\n"
                 "  kerma                        open the settings\n"
                 "  kerma <page>                 keys, displays, layout, look, input, sound, security, system\n"
                 "  kerma get <option>           e.g. general:gaps_in\n"
                 "  kerma set <option> <value>   save a Hyprland option\n"
                 "  kerma reset <option>         hand the value back to your own files\n"
                 "  kerma bindings               every key binding as JSON\n"
                 "  kerma layout-cycle [layouts] what Super + L cycles (dwindle scrolling floating)\n");
    return 1;
}

// Super + L runs this: no window and no Qt app, so it stays quick. The
// layouts to cycle through come from Kerma's settings.
static int cycleLayout(const QString &direction) {
    QFile settings(QDir::homePath() + "/.config/kerma/settings.json");
    QStringList modes{"dwindle", "scrolling", "floating"};
    if (settings.open(QIODevice::ReadOnly)) {
        const QJsonValue stored = QJsonDocument::fromJson(settings.readAll()).object().value("layoutCycle");
        if (stored.isArray()) {
            modes.clear();
            for (const auto &m : stored.toArray()) modes << m.toString();
        }
    }
    QFile script(":/cycle-layout.sh");
    if (!script.open(QIODevice::ReadOnly))
        return 1;
    const QByteArray code = script.readAll();
    QList<QByteArray> args{"bash", "-c", code, "kerma", direction == "back" ? "back" : "next"};
    for (const auto &m : modes) args << m.toUtf8();
    std::vector<char *> argv;
    for (auto &a : args) argv.push_back(a.data());
    argv.push_back(nullptr);
    execvp("bash", argv.data());
    return 1;
}

int main(int argc, char *argv[]) {
    if (argc > 1 && QByteArray(argv[1]) == "cycle-layout")
        return cycleLayout(argc > 2 ? QString::fromLocal8Bit(argv[2]) : QString());

    static const QStringList commands{"get", "set", "reset", "bindings", "layout-cycle", "help", "--help", "-h"};
    if (argc > 1 && commands.contains(QString::fromLocal8Bit(argv[1]))) {
        qputenv("QT_QPA_PLATFORM", "offscreen");
        QGuiApplication app(argc, argv);
        return runCommand(app.arguments().mid(1));
    }

    QGuiApplication app(argc, argv);
    app.setApplicationName("kerma");
    app.setApplicationDisplayName("Kerma");
    app.setApplicationVersion("0.2.0");

    // Matches the window to kerma.desktop, so the compositor (Wayland app_id)
    // and the launcher pick up the installed icon.
    app.setDesktopFileName("kerma");
    app.setWindowIcon(QIcon::fromTheme("kerma"));

    // Dense Material controls fit a settings list better than the touch sizes.
    qputenv("QT_QUICK_CONTROLS_MATERIAL_VARIANT", "Dense");
    QQuickStyle::setStyle("Material");

    // Installed before anything is translated, and every qsTr() binding is
    // re-evaluated when the language changes.
    Translator translator;
    app.installTranslator(&translator);

    Theme theme;
    Backend backend;
    backend.setUiLanguage(translator.language());

    QQmlApplicationEngine engine;
    QObject::connect(&translator, &Translator::changed, &engine, [&] {
        backend.setUiLanguage(translator.language());
        engine.retranslate();
    });
    engine.rootContext()->setContextProperty("translator", &translator);
    engine.rootContext()->setContextProperty("theme", &theme);
    engine.rootContext()->setContextProperty("backend", &backend);
    const QStringList args = app.arguments();
    engine.rootContext()->setContextProperty("startPage", args.size() > 1 ? args.at(1) : QString());
    engine.load(QUrl("qrc:/Main.qml"));
    if (engine.rootObjects().isEmpty())
        return 1;

    // KERMA_SCREENSHOTS=<dir> saves every page as a PNG and quits; used for
    // checking the layout offscreen and for the README.
    const QString shots = qEnvironmentVariable("KERMA_SCREENSHOTS");
    if (!shots.isEmpty()) {
        auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
        auto *page = new int(0);
        auto *timer = new QTimer(&app);
        QObject::connect(timer, &QTimer::timeout, &app, [=, &app] {
            const int count = window->property("pages").toList().size();
            window->grabWindow().save(QString("%1/%2.png").arg(shots).arg(*page));
            if (++*page >= count) {
                app.quit();
                return;
            }
            window->setProperty("current", *page);
        });
        timer->start(1500);
    }

    return app.exec();
}
