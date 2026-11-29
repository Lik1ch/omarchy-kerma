#include "backend.h"

#include <QJsonArray>
#include <QJsonDocument>

#include "proc.h"

// A monitor is remembered by its description ("desc:…"), so its settings
// follow it to whichever port it is plugged into.
static QString outputKey(const QJsonObject &m) {
    const QString description = m.value("description").toString().trimmed();
    return description.isEmpty() ? m.value("name").toString() : "desc:" + description;
}

QVariantList Backend::monitors() {
    QVariantList list;
    const QJsonArray all = QJsonDocument::fromJson(hyprctl({"-j", "monitors", "all"}).toUtf8()).array();
    for (const auto &value : all) {
        const QJsonObject m = value.toObject();
        QVariantMap out;
        out["name"] = m.value("name").toString();
        out["description"] = m.value("description").toString();
        out["make"] = m.value("make").toString();
        out["model"] = m.value("model").toString();
        out["output"] = outputKey(m);
        out["width"] = m.value("width").toInt();
        out["height"] = m.value("height").toInt();
        out["x"] = m.value("x").toInt();
        out["y"] = m.value("y").toInt();
        out["scale"] = m.value("scale").toDouble();
        out["transform"] = m.value("transform").toInt();
        out["disabled"] = m.value("disabled").toBool();
        out["focused"] = m.value("focused").toBool();
        out["mode"] = QString("%1x%2@%3").arg(m.value("width").toInt()).arg(m.value("height").toInt())
                          .arg(m.value("refreshRate").toDouble(), 0, 'f', 2);
        QStringList modes;
        for (const auto &mode : m.value("availableModes").toArray()) {
            QString text = mode.toString();
            text.remove("Hz");
            if (!modes.contains(text))
                modes << text;
        }
        if (modes.isEmpty())
            modes << out["mode"].toString();
        out["modes"] = modes;
        list << out;
    }
    return list;
}

static QString monitorExpression(const QVariantMap &c) {
    const QString output = Store::luaString(c.value("output").toString());
    if (c.value("disabled").toBool())
        return "hl.monitor({ output = " + output + ", disabled = true })";
    return QString("hl.monitor({ output = %1, mode = %2, position = %3, scale = %4, transform = %5 })")
        .arg(output, Store::luaString(c.value("mode").toString()),
             Store::luaString(QString("%1x%2").arg(c.value("x").toInt()).arg(c.value("y").toInt())),
             Store::luaValue(QJsonValue(c.value("scale").toDouble())), QString::number(c.value("transform").toInt()));
}

static bool evalMonitors(const QVariantList &configs, QString *error) {
    // Enabled displays first, so turning one off never leaves no display on.
    QVariantList ordered;
    for (const auto &c : configs) if (!c.toMap().value("disabled").toBool()) ordered << c;
    for (const auto &c : configs) if (c.toMap().value("disabled").toBool()) ordered << c;
    for (const auto &c : ordered) {
        const ProcResult r = runProc("hyprctl", {"eval", monitorExpression(c.toMap())}, 5000);
        if (!r.ok || (!r.out.trimmed().isEmpty() && r.out.trimmed() != "ok")) {
            if (error) *error = (r.out + r.err).trimmed();
            return false;
        }
    }
    return true;
}

bool Backend::previewMonitors(const QVariantList &configs) {
    if (!m_hyprland) {
        emit notice("Hyprland не запущено", true);
        return false;
    }
    int enabled = 0;
    for (const auto &c : configs)
        if (!c.toMap().value("disabled").toBool()) ++enabled;
    if (enabled == 0) {
        emit notice("Хоча б один монітор має лишитися увімкненим.", true);
        return false;
    }
    m_monitorSnapshot = monitors();
    QString error;
    if (!evalMonitors(configs, &error)) {
        revertMonitors();
        emit notice(QStringLiteral("Hyprland не прийняв налаштування монітора:\n%1").arg(error), true);
        return false;
    }
    return true;
}

void Backend::revertMonitors() {
    if (!m_monitorSnapshot.isEmpty())
        evalMonitors(m_monitorSnapshot, nullptr);
    m_monitorSnapshot.clear();
    bump();
}

bool Backend::keepMonitors(const QVariantList &configs) {
    m_monitorSnapshot.clear();
    const QJsonObject previous = m_store.data();
    QJsonObject stored = m_store.monitors();
    for (const auto &value : configs) {
        const QVariantMap c = value.toMap();
        QJsonObject m;
        if (c.value("disabled").toBool()) {
            m["disabled"] = true;
        } else {
            m["mode"] = c.value("mode").toString();
            m["position"] = QString("%1x%2").arg(c.value("x").toInt()).arg(c.value("y").toInt());
            m["scale"] = c.value("scale").toDouble();
            m["transform"] = c.value("transform").toInt();
        }
        stored[c.value("output").toString()] = m;
    }
    m_store.setMonitors(stored);
    return apply(previous, QStringLiteral("Налаштування моніторів збережено"));
}

bool Backend::resetMonitors() {
    const QJsonObject previous = m_store.data();
    m_store.setMonitors({});
    const bool ok = apply(previous, QStringLiteral("Монітори повернуто до ваших файлів"));
    // Monitor rules only take effect on a reload that includes monitors.
    if (ok && m_hyprland)
        hyprctl({"reload"});
    bump();
    return ok;
}
