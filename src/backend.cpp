#include "backend.h"

#include <QDesktopServices>
#include <QDir>
#include <QFile>
#include <QJsonArray>
#include <QJsonDocument>
#include <QStandardPaths>
#include <QTimer>
#include <QUrl>

#include "proc.h"

static QString home(const QString &configHome, const QString &relative) {
    return configHome + "/" + relative;
}

Backend::Backend(const QString &configHome, QObject *parent)
    : QObject(parent),
      m_configHome(configHome.isEmpty() ? QDir::homePath() + "/.config" : configHome),
      m_store(home(m_configHome, "kerma/settings.json"), home(m_configHome, "hypr/kerma.lua"),
              home(m_configHome, "hypr/hyprland.lua")) {
    m_hyprland = !qEnvironmentVariableIsEmpty("HYPRLAND_INSTANCE_SIGNATURE") &&
                 !QStandardPaths::findExecutable("hyprctl").isEmpty();
    m_store.load();
}

void Backend::bump() {
    ++m_revision;
    emit changed();
}

QString Backend::hyprctl(const QStringList &args) const {
    if (!m_hyprland)
        return {};
    return runProc("hyprctl", args, 5000).out;
}

bool Backend::apply(const QJsonObject &previous, const QString &success) {
    QString error;
    QFile oldLua(m_store.luaPath());
    QByteArray oldLuaContent;
    const bool hadLua = oldLua.open(QIODevice::ReadOnly);
    if (hadLua)
        oldLuaContent = oldLua.readAll();
    oldLua.close();

    const QString errorsBefore = hyprctl({"configerrors"}).trimmed();

    if (!m_store.save(&error) || !m_store.ensureRequired(&error)) {
        m_store.setData(previous);
        m_store.save(nullptr);
        emit notice(error, true);
        bump();
        return false;
    }

    if (m_hyprland) {
        hyprctl({"reload", "config-only"});
        const QString errorsAfter = hyprctl({"configerrors"}).trimmed();
        if (!errorsAfter.isEmpty() && errorsAfter != errorsBefore) {
            // Hyprland rejected something we wrote: put the old file back so
            // the desktop keeps working, and say what went wrong.
            m_store.setData(previous);
            m_store.save(nullptr);
            if (hadLua)
                writeFileAtomically(m_store.luaPath(), oldLuaContent, nullptr);
            hyprctl({"reload", "config-only"});
            emit notice(QStringLiteral("Hyprland відхилив зміну, її скасовано:\n%1").arg(errorsAfter), true);
            bump();
            return false;
        }
    }
    if (!success.isEmpty())
        emit notice(success, false);
    bump();
    return true;
}

void Backend::runAsync(const QString &program, const QStringList &args, const QString &success) {
    auto *process = new QProcess(this);
    m_busy = true;
    emit busyChanged();
    connect(process, &QProcess::finished, this, [this, process, success, program](int code, QProcess::ExitStatus status) {
        m_busy = false;
        emit busyChanged();
        if (code == 0 && status == QProcess::NormalExit) {
            if (!success.isEmpty())
                emit notice(success, false);
        } else {
            QString err = QString::fromUtf8(process->readAllStandardError()).trimmed();
            emit notice(QStringLiteral("Не вдалося виконати %1%2").arg(program, err.isEmpty() ? QString() : ":\n" + err), true);
        }
        process->deleteLater();
        bump();
    });
    connect(process, &QProcess::errorOccurred, this, [this, program](QProcess::ProcessError e) {
        if (e == QProcess::FailedToStart) {
            m_busy = false;
            emit busyChanged();
            emit notice(QStringLiteral("Програму %1 не знайдено").arg(program), true);
        }
    });
    process->start(program, args);
}

// ---- Hyprland options ------------------------------------------------------

QVariant Backend::option(const QString &name) {
    const QJsonObject stored = m_store.options();
    const QString out = hyprctl({"-j", "getoption", name});
    const QJsonObject o = QJsonDocument::fromJson(out.toUtf8()).object();
    if (o.contains("int")) return o.value("int").toInt();
    if (o.contains("float")) return o.value("float").toDouble();
    if (o.contains("bool")) return o.value("bool").toBool();
    if (o.contains("str")) return o.value("str").toString();
    if (o.contains("css")) return o.value("css").toString().section(' ', 0, 0).toInt();
    // Without Hyprland (or for an unknown option), show what we saved.
    return stored.value(name).toVariant();
}

bool Backend::isOverridden(const QString &name) const {
    return m_store.options().contains(name);
}

static QString evalExpression(const QString &name, const QVariant &value) {
    const QStringList path = name.split(':');
    QString expr = Store::luaValue(QJsonValue::fromVariant(value));
    for (int i = path.size() - 1; i >= 0; --i) {
        static const QRegularExpression identifier("^[A-Za-z_][A-Za-z0-9_]*$");
        const QString key = identifier.match(path[i]).hasMatch() ? path[i] : "[" + Store::luaString(path[i]) + "]";
        expr = "{ " + key + " = " + expr + " }";
    }
    return "hl.config(" + expr + ")";
}

void Backend::previewOption(const QString &name, const QVariant &value) {
    if (m_hyprland)
        runProc("hyprctl", {"eval", evalExpression(name, value)}, 3000);
}

bool Backend::setOption(const QString &name, const QVariant &value) {
    const QJsonObject previous = m_store.data();
    QJsonObject opts = m_store.options();
    opts[name] = QJsonValue::fromVariant(value);
    m_store.setOptions(opts);
    return apply(previous, {});
}

bool Backend::resetOption(const QString &name) {
    const QJsonObject previous = m_store.data();
    QJsonObject opts = m_store.options();
    if (!opts.contains(name))
        return true;
    opts.remove(name);
    m_store.setOptions(opts);
    // A reload starts from Hyprland's defaults and re-reads every file, so
    // the value falls back to whatever the user's own config says.
    return apply(previous, QStringLiteral("Повернуто типове значення"));
}

void Backend::openFile(const QString &path) {
    QDesktopServices::openUrl(QUrl::fromLocalFile(path));
}
