QT += core gui widgets qml quick quickcontrols2 network dbus

CONFIG += c++17 release
TARGET = aether
TEMPLATE = app

APP_VER = $$cat(VERSION)
DEFINES += AETHER_APP_VERSION=\\\"$$APP_VER\\\"

HEADERS += \
    src/backend.h \
    src/theme.h \
    src/translator.h

SOURCES += \
    src/main.cpp \
    src/backend.cpp \
    src/theme.cpp \
    src/translator.cpp

RESOURCES += src/resources.qrc

HEADERS += src/vpnconfig.h
SOURCES += src/vpnconfig.cpp
