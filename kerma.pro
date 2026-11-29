QT += core gui qml quick quickcontrols2

CONFIG += c++17 release
TARGET = kerma
TEMPLATE = app

HEADERS += \
    src/proc.h \
    src/store.h \
    src/keys.h \
    src/backend.h \
    src/theme.h \
    src/translator.h \
    src/i18n.h

SOURCES += \
    src/main.cpp \
    src/proc.cpp \
    src/store.cpp \
    src/keys.cpp \
    src/backend.cpp \
    src/bindings.cpp \
    src/monitors.cpp \
    src/system.cpp \
    src/security.cpp \
    src/theme.cpp \
    src/translator.cpp

RESOURCES += src/resources.qrc

target.path = /usr/bin
INSTALLS += target
