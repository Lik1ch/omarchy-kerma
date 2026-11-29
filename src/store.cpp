#include "store.h"

#include <QDateTime>
#include <QDir>
#include <QFile>
#include <QFileInfo>
#include <QJsonDocument>
#include <QRegularExpression>
#include <QSaveFile>

static const char *kRequireLine = "require(\"hypr.kerma\")";

bool writeFileAtomically(const QString &path, const QByteArray &content, QString *error) {
    QDir().mkpath(QFileInfo(path).absolutePath());
    QSaveFile file(path);
    if (!file.open(QIODevice::WriteOnly) || file.write(content) != content.size() || !file.commit()) {
        if (error)
            *error = QStringLiteral("Не вдалося записати %1: %2").arg(path, file.errorString());
        return false;
    }
    return true;
}

Store::Store(const QString &settingsPath, const QString &luaPath, const QString &hyprlandLua)
    : m_settingsPath(settingsPath), m_luaPath(luaPath), m_hyprlandLua(hyprlandLua) {}

void Store::load() {
    QFile file(m_settingsPath);
    m_data = {};
    if (file.open(QIODevice::ReadOnly))
        m_data = QJsonDocument::fromJson(file.readAll()).object();
}

bool Store::save(QString *error) {
    if (!writeFileAtomically(m_settingsPath, QJsonDocument(m_data).toJson(QJsonDocument::Indented), error))
        return false;
    return writeFileAtomically(m_luaPath, generateLua().toUtf8(), error);
}

bool Store::isRequired() const {
    QFile file(m_hyprlandLua);
    if (!file.open(QIODevice::ReadOnly))
        return false;
    const QString text = QString::fromUtf8(file.readAll());
    static const QRegularExpression line(R"(^\s*require\s*\(?\s*["']hypr\.kerma["'])",
                                         QRegularExpression::MultilineOption);
    return line.match(text).hasMatch();
}

bool Store::ensureRequired(QString *error) {
    if (isRequired())
        return true;
    QFile file(m_hyprlandLua);
    if (!file.open(QIODevice::ReadOnly)) {
        if (error)
            *error = QStringLiteral("Не знайдено %1").arg(m_hyprlandLua);
        return false;
    }
    QByteArray text = file.readAll();
    file.close();

    // Keep the original next to it, the way Omarchy's own tools back up.
    const QString backup = m_hyprlandLua + ".bak." + QString::number(QDateTime::currentSecsSinceEpoch());
    if (!QFile::copy(m_hyprlandLua, backup)) {
        if (error)
            *error = QStringLiteral("Не вдалося зробити резервну копію %1").arg(m_hyprlandLua);
        return false;
    }
    if (!text.endsWith('\n'))
        text += '\n';
    text += "\n-- Налаштування, змінені в застосунку «Керма». Завантажуються останніми.\n";
    text += kRequireLine;
    text += '\n';
    return writeFileAtomically(m_hyprlandLua, text, error);
}

QString Store::luaString(const QString &value) {
    QString out = "\"";
    for (const QChar c : value) {
        if (c == '\\') out += "\\\\";
        else if (c == '"') out += "\\\"";
        else if (c == '\n') out += "\\n";
        else if (c == '\r') out += "\\r";
        else if (c == '\t') out += "\\t";
        else out += c;
    }
    return out + "\"";
}

QString Store::shellQuote(const QString &value) {
    QString escaped = value;
    escaped.replace("'", "'\\''");
    return "'" + escaped + "'";
}

QString Store::luaValue(const QJsonValue &value) {
    if (value.isBool())
        return value.toBool() ? "true" : "false";
    if (value.isDouble()) {
        const double d = value.toDouble();
        if (d == static_cast<long long>(d))
            return QString::number(static_cast<long long>(d));
        return QString::number(d, 'g', 6);
    }
    if (value.isObject())
        return luaTable(value.toObject(), 0);
    return luaString(value.toString());
}

static QString luaKey(const QString &key) {
    static const QRegularExpression identifier("^[A-Za-z_][A-Za-z0-9_]*$");
    return identifier.match(key).hasMatch() ? key : "[" + Store::luaString(key) + "]";
}

QString Store::luaTable(const QJsonObject &nested, int indent) {
    QStringList parts;
    for (auto it = nested.begin(); it != nested.end(); ++it)
        parts << luaKey(it.key()) + " = " + (it.value().isObject() ? luaTable(it.value().toObject(), indent + 1)
                                                                    : luaValue(it.value()));
    return "{ " + parts.join(", ") + " }";
}

// Hyprland option names use colons for nesting (decoration:blur:enabled);
// hl.config takes the same thing as nested tables.
static void insertNested(QJsonObject &root, const QStringList &path, const QJsonValue &value) {
    if (path.size() == 1) {
        root[path.first()] = value;
        return;
    }
    QJsonObject child = root.value(path.first()).toObject();
    insertNested(child, path.mid(1), value);
    root[path.first()] = child;
}

QString Store::generateLua() const {
    QStringList lines;
    lines << "-- Згенеровано застосунком «Керма». Не редагуйте вручну:"
          << "-- змініть це в «Кермі» або видаліть рядок, щоб повернути значення"
          << "-- з ваших власних файлів конфігурації."
          << "";

    const QJsonObject opts = options();
    if (!opts.isEmpty()) {
        QJsonObject nested;
        for (auto it = opts.begin(); it != opts.end(); ++it)
            insertNested(nested, it.key().split(':'), it.value());
        lines << "-- Параметри Hyprland";
        for (auto it = nested.begin(); it != nested.end(); ++it)
            lines << "hl.config({ " + luaKey(it.key()) + " = " +
                         (it.value().isObject() ? luaTable(it.value().toObject()) : luaValue(it.value())) + " })";
        lines << "";
    }

    const QJsonObject mons = monitors();
    if (!mons.isEmpty()) {
        lines << "-- Монітори";
        for (auto it = mons.begin(); it != mons.end(); ++it) {
            const QJsonObject m = it.value().toObject();
            if (m.value("disabled").toBool()) {
                lines << "hl.monitor({ output = " + luaString(it.key()) + ", disabled = true })";
                continue;
            }
            QStringList fields{"output = " + luaString(it.key())};
            fields << "mode = " + luaString(m.value("mode").toString("preferred"));
            fields << "position = " + luaString(m.value("position").toString("auto"));
            fields << "scale = " + luaValue(m.value("scale").isUndefined() ? QJsonValue(1) : m.value("scale"));
            if (m.value("transform").toInt() != 0)
                fields << "transform = " + QString::number(m.value("transform").toInt());
            lines << "hl.monitor({ " + fields.join(", ") + " })";
        }
        lines << "";
    }

    const QJsonArray binds = bindings();
    if (!binds.isEmpty()) {
        lines << "-- Комбінації клавіш";
        for (const auto &entry : binds) {
            const QJsonObject b = entry.toObject();
            const QString type = b.value("type").toString();
            if (type == "disable") {
                lines << "hl.unbind(" + luaString(b.value("keys").toString()) + ")";
            } else if (type == "add") {
                lines << "o.rebind(" + luaString(b.value("keys").toString()) + ", " +
                             luaString(b.value("description").toString()) + ", " +
                             luaString(b.value("command").toString()) + ")";
            } else if (type == "move") {
                const QString action = b.value("kind").toString() == "lua" ? b.value("arg").toString()
                                                                           : luaString(b.value("arg").toString());
                const QString description = b.value("description").toString();
                const QString opts = b.value("options").toString();
                lines << "hl.unbind(" + luaString(b.value("from").toString()) + ")";
                lines << "o.rebind(" + luaString(b.value("to").toString()) + ", " +
                             (description.isEmpty() ? QString("nil") : luaString(description)) + ", " + action +
                             (opts.isEmpty() ? QString() : ", " + opts) + ")";
            }
        }
        lines << "";
    }
    return lines.join('\n');
}
