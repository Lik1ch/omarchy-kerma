QT += core gui testlib
CONFIG += c++17 testcase
TARGET = kerma_tests
INCLUDEPATH += ../src
HEADERS += ../src/store.h ../src/keys.h ../src/translator.h ../src/i18n.h
SOURCES += kerma_tests.cpp ../src/store.cpp ../src/keys.cpp ../src/translator.cpp
RESOURCES += ../src/resources.qrc
