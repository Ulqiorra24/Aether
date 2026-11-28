QT += core gui quick quickcontrols2 testlib network dbus
CONFIG += c++17 testcase
TARGET = aether_tests
TEMPLATE = app

APP_VER = $$cat(../VERSION)
DEFINES += AETHER_APP_VERSION=\\\"$$APP_VER\\\"

INCLUDEPATH += ../src

HEADERS += ../src/backend.h ../src/theme.h ../src/translator.h
SOURCES += aether_tests.cpp ../src/backend.cpp ../src/theme.cpp ../src/translator.cpp

HEADERS += ../src/vpnconfig.h
SOURCES += ../src/vpnconfig.cpp
