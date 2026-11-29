#include "keys.h"

#include "i18n.h"

#include <QHash>
#include <QRegularExpression>
#include <QStringList>
#include <Qt>

namespace {

const QHash<quint32, QString> &byKeycode() {
    static const QHash<quint32, QString> map = [] {
        QHash<quint32, QString> m;
        const char *digits = "1234567890";
        for (int i = 0; i < 10; ++i) m.insert(10 + i, QString(QChar(digits[i])));
        const char *row1 = "QWERTYUIOP", *row2 = "ASDFGHJKL", *row3 = "ZXCVBNM";
        for (int i = 0; i < 10; ++i) m.insert(24 + i, QString(QChar(row1[i])));
        for (int i = 0; i < 9; ++i) m.insert(38 + i, QString(QChar(row2[i])));
        for (int i = 0; i < 7; ++i) m.insert(52 + i, QString(QChar(row3[i])));
        m.insert(9, "ESCAPE"); m.insert(20, "MINUS"); m.insert(21, "EQUAL");
        m.insert(22, "BACKSPACE"); m.insert(23, "TAB"); m.insert(34, "BRACKETLEFT");
        m.insert(35, "BRACKETRIGHT"); m.insert(36, "RETURN"); m.insert(47, "SEMICOLON");
        m.insert(48, "APOSTROPHE"); m.insert(49, "GRAVE"); m.insert(51, "BACKSLASH");
        m.insert(59, "COMMA"); m.insert(60, "PERIOD"); m.insert(61, "SLASH");
        m.insert(65, "SPACE");
        for (int i = 0; i < 10; ++i) m.insert(67 + i, "F" + QString::number(i + 1));
        m.insert(95, "F11"); m.insert(96, "F12");
        m.insert(107, "PRINT"); m.insert(110, "HOME"); m.insert(111, "UP");
        m.insert(112, "PRIOR"); m.insert(113, "LEFT"); m.insert(114, "RIGHT");
        m.insert(115, "END"); m.insert(116, "DOWN"); m.insert(117, "NEXT");
        m.insert(118, "INSERT"); m.insert(119, "DELETE");
        return m;
    }();
    return map;
}

const QHash<int, QString> &byQtKey() {
    static const QHash<int, QString> map = {
        {Qt::Key_VolumeUp, "XF86AudioRaiseVolume"}, {Qt::Key_VolumeDown, "XF86AudioLowerVolume"},
        {Qt::Key_VolumeMute, "XF86AudioMute"}, {Qt::Key_MicMute, "XF86AudioMicMute"},
        {Qt::Key_MediaPlay, "XF86AudioPlay"}, {Qt::Key_MediaPause, "XF86AudioPause"},
        {Qt::Key_MediaTogglePlayPause, "XF86AudioPlay"}, {Qt::Key_MediaNext, "XF86AudioNext"},
        {Qt::Key_MediaPrevious, "XF86AudioPrev"}, {Qt::Key_MediaStop, "XF86AudioStop"},
        {Qt::Key_MonBrightnessUp, "XF86MonBrightnessUp"}, {Qt::Key_MonBrightnessDown, "XF86MonBrightnessDown"},
        {Qt::Key_Calculator, "XF86Calculator"}, {Qt::Key_Print, "PRINT"},
        {Qt::Key_Escape, "ESCAPE"}, {Qt::Key_Return, "RETURN"}, {Qt::Key_Enter, "RETURN"},
        {Qt::Key_Space, "SPACE"}, {Qt::Key_Tab, "TAB"}, {Qt::Key_Backspace, "BACKSPACE"},
        {Qt::Key_Delete, "DELETE"}, {Qt::Key_Insert, "INSERT"}, {Qt::Key_Home, "HOME"},
        {Qt::Key_End, "END"}, {Qt::Key_PageUp, "PRIOR"}, {Qt::Key_PageDown, "NEXT"},
        {Qt::Key_Left, "LEFT"}, {Qt::Key_Right, "RIGHT"}, {Qt::Key_Up, "UP"}, {Qt::Key_Down, "DOWN"},
    };
    return map;
}

const QHash<QString, QString> &prettyNames() {
    static const QHash<QString, QString> map = {
        {"SUPER", "Super"}, {"SHIFT", "Shift"}, {"CTRL", "Ctrl"}, {"CONTROL", "Ctrl"}, {"ALT", "Alt"},
        {"RETURN", "Enter"}, {"SPACE", "Space"}, {"ESCAPE", "Esc"}, {"BACKSPACE", "Backspace"},
        {"TAB", "Tab"}, {"DELETE", "Delete"}, {"INSERT", "Insert"}, {"HOME", "Home"}, {"END", "End"},
        {"PRIOR", "PgUp"}, {"NEXT", "PgDn"}, {"LEFT", "←"}, {"RIGHT", "→"}, {"UP", "↑"}, {"DOWN", "↓"},
        {"MINUS", "-"}, {"EQUAL", "="}, {"COMMA", ","}, {"PERIOD", "."}, {"SLASH", "/"},
        {"BACKSLASH", "\\"}, {"SEMICOLON", ";"}, {"APOSTROPHE", "'"}, {"GRAVE", "`"},
        {"BRACKETLEFT", "["}, {"BRACKETRIGHT", "]"}, {"PRINT", "PrtSc"},
        {"XF86AUDIORAISEVOLUME", "Volume up"}, {"XF86AUDIOLOWERVOLUME", "Volume down"},
        {"XF86AUDIOMUTE", "Mute"}, {"XF86AUDIOMICMUTE", "Microphone"}, {"XF86AUDIOPLAY", "Play"},
        {"XF86AUDIOPAUSE", "Pause"}, {"XF86AUDIONEXT", "Next"}, {"XF86AUDIOPREV", "Previous"},
        {"XF86MONBRIGHTNESSUP", "Brightness up"}, {"XF86MONBRIGHTNESSDOWN", "Brightness down"},
        {"XF86CALCULATOR", "Calculator"}, {"MOUSE:272", "Left mouse button"},
        {"MOUSE:273", "Right mouse button"}, {"MOUSE:274", "Middle mouse button"},
        {"MOUSE_DOWN", "Wheel down"}, {"MOUSE_UP", "Wheel up"},
    };
    return map;
}

const QStringList kModifierOrder{"SUPER", "CTRL", "ALT", "SHIFT"};

} // namespace

namespace Keys {

bool isModifier(int key) {
    return key == Qt::Key_Shift || key == Qt::Key_Control || key == Qt::Key_Alt || key == Qt::Key_Meta ||
           key == Qt::Key_Super_L || key == Qt::Key_Super_R || key == Qt::Key_AltGr || key == Qt::Key_Hyper_L ||
           key == Qt::Key_Hyper_R || key == Qt::Key_CapsLock || key == Qt::Key_NumLock;
}

QString combo(int qtKey, int qtModifiers, quint32 scanCode) {
    if (isModifier(qtKey))
        return {};
    QString key;
    if (byQtKey().contains(qtKey) && !(qtKey >= Qt::Key_Space && qtKey <= Qt::Key_AsciiTilde && qtKey != Qt::Key_Space))
        key = byQtKey().value(qtKey);
    if (key.isEmpty())
        key = byKeycode().value(scanCode);
    if (key.isEmpty() && qtKey >= Qt::Key_A && qtKey <= Qt::Key_Z)
        key = QString(QChar(qtKey));
    if (key.isEmpty() && scanCode > 0)
        key = "code:" + QString::number(scanCode);
    if (key.isEmpty())
        return {};

    QStringList parts;
    if (qtModifiers & Qt::MetaModifier) parts << "SUPER";
    if (qtModifiers & Qt::ControlModifier) parts << "CTRL";
    if (qtModifiers & Qt::AltModifier) parts << "ALT";
    if (qtModifiers & Qt::ShiftModifier) parts << "SHIFT";
    parts << key;
    return parts.join(" + ");
}

// One spelling per combination, so "SUPER SHIFT + f" and "SUPER + SHIFT + F"
// compare equal.
QString normalize(const QString &keys) {
    QStringList mods;
    QString key;
    auto modifier = [](const QString &word) {
        const QString upper = word.toUpper();
        if (upper == "CONTROL") return QString("CTRL");
        if (upper == "WIN" || upper == "LOGO" || upper == "MOD4") return QString("SUPER");
        return kModifierOrder.contains(upper) ? upper : QString();
    };
    for (const QString &raw : keys.split('+', Qt::SkipEmptyParts)) {
        const QString part = raw.trimmed();
        if (part.isEmpty())
            continue;
        // "SUPER SHIFT" is a run of modifiers; anything else in a part is the
        // key, spaces and all ("switch:on:Lid Switch").
        const QStringList words = part.split(' ', Qt::SkipEmptyParts);
        bool allModifiers = true;
        for (const QString &w : words)
            if (modifier(w).isEmpty()) allModifiers = false;
        if (allModifiers) {
            for (const QString &w : words)
                if (!mods.contains(modifier(w))) mods << modifier(w);
        } else {
            key = part.startsWith("XF86") || part.contains(':') ? part : part.toUpper();
        }
    }
    QStringList ordered;
    for (const auto &m : kModifierOrder)
        if (mods.contains(m)) ordered << m;
    if (!key.isEmpty()) ordered << key;
    return ordered.join(" + ");
}

QString pretty(const QString &keys) {
    static const QHash<QString, QString> codes = [] {
        QHash<QString, QString> m;
        for (auto it = byKeycode().begin(); it != byKeycode().end(); ++it)
            m.insert("CODE:" + QString::number(it.key()), it.value());
        return m;
    }();
    const QString n = normalize(keys);
    if (n.startsWith("switch:on:", Qt::CaseInsensitive))
        return T("Switch “%1”: on").arg(n.mid(10));
    if (n.startsWith("switch:off:", Qt::CaseInsensitive))
        return T("Switch “%1”: off").arg(n.mid(11));
    QStringList out;
    for (const QString &part : n.split(" + ", Qt::SkipEmptyParts)) {
        QString upper = part.toUpper();
        if (codes.contains(upper)) upper = codes.value(upper);
        out << (prettyNames().contains(upper) ? Tr(prettyNames().value(upper)) : upper.length() == 1 ? upper : part);
    }
    return out.join(" + ");
}

} // namespace Keys
