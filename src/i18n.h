#pragma once

#include <QCoreApplication>
#include <QString>

// C++ strings are written in English and looked up in the catalog of the
// current language (src/i18n/<code>.json) by the Translator.
inline QString T(const char *text) {
    return QCoreApplication::translate("Kerma", text);
}

// For English kept in tables and translated only when shown, so a language
// switch reaches it too.
inline QString Tr(const QString &english) {
    return QCoreApplication::translate("Kerma", english.toUtf8().constData());
}
