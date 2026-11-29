QT += core testlib
CONFIG += c++17 testcase
TARGET = kerma_tests
INCLUDEPATH += ../src
HEADERS += ../src/store.h ../src/keys.h
SOURCES += kerma_tests.cpp ../src/store.cpp ../src/keys.cpp
