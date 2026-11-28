// Aether VPN Linux Client (Omarchy / Arch Linux)

#include <cstdio>
#include <QApplication>
#include <QFileInfo>
#include <QLocalServer>
#include <QLocalSocket>
#include <QLockFile>
#include <QMenu>
#include <QProcess>
#include <QQuickWindow>
#include <QStandardPaths>
#include <QSystemTrayIcon>
#include <QIcon>
#include <QQmlApplicationEngine>
#include <QQmlContext>
#include <QQuickStyle>
#include <QUrl>

#include "backend.h"
#include "theme.h"
#include "translator.h"

#ifndef AETHER_APP_VERSION
#define AETHER_APP_VERSION "0.1"
#endif

int main(int argc, char *argv[]) {
    if (argc > 1 && qstrcmp(argv[1], "--version") == 0) {
        std::printf("Aether %s\n", AETHER_APP_VERSION);
        return 0;
    }

    QApplication app(argc, argv);
    app.setApplicationName("aether");
    app.setApplicationVersion(QStringLiteral(AETHER_APP_VERSION));

    app.setDesktopFileName("aether-vpn");
    const QString socketPath = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation)
                               + "/aether-vpn-window";
    QLockFile instanceLock(socketPath + ".lock");
    if (!instanceLock.tryLock(0)) {
        QLocalSocket peer;
        peer.connectToServer(socketPath);
        return peer.waitForConnected(1500) ? 0 : 1;
    }
    QLocalServer::removeServer(socketPath);
    QLocalServer instanceServer;
    instanceServer.setSocketOptions(QLocalServer::UserAccessOption);
    if (!instanceServer.listen(socketPath)) return 1;

    const QIcon icon = QIcon::fromTheme("aether-vpn", QIcon(
        QFileInfo(app.applicationDirPath() + "/../share/aether-vpn.png").isReadable()
            ? app.applicationDirPath() + "/../share/aether-vpn.png"
            : QStringLiteral(":/aether_logo.svg")));
    app.setWindowIcon(icon);

    QQuickStyle::setStyle("Material");

    Translator translator;
    app.installTranslator(&translator);

    Theme theme;
    Backend backend;

    QQmlApplicationEngine engine;
    QObject::connect(&translator, &Translator::changed, &engine, &QQmlEngine::retranslate);
    engine.rootContext()->setContextProperty("translator", &translator);
    engine.rootContext()->setContextProperty("theme", &theme);
    engine.rootContext()->setContextProperty("backend", &backend);
    engine.load(QUrl("qrc:/Main.qml"));
    if (engine.rootObjects().isEmpty())
        return 1;

    auto *window = qobject_cast<QQuickWindow *>(engine.rootObjects().first());
    if (!window) return 1;
    const auto showWindow = [window] {
        if (!window->isVisible() || window->windowState() == Qt::WindowMinimized)
            window->showNormal();
        window->raise();
        window->requestActivate();
    };
    QObject::connect(&instanceServer, &QLocalServer::newConnection, window, [&] {
        while (auto *peer = instanceServer.nextPendingConnection()) peer->deleteLater();
        showWindow();
    });

    QMenu trayMenu;
    trayMenu.addAction(QObject::tr("Открыть Aether VPN"), window, showWindow);
    trayMenu.addSeparator();
    trayMenu.addAction(QObject::tr("Выйти из Aether VPN"), &app, &QApplication::quit);
    QSystemTrayIcon tray(icon);
    tray.setToolTip("Aether VPN");
    tray.setContextMenu(&trayMenu);
    QObject::connect(&tray, &QSystemTrayIcon::activated, window,
                     [showWindow](QSystemTrayIcon::ActivationReason reason) {
        if (reason == QSystemTrayIcon::Trigger || reason == QSystemTrayIcon::DoubleClick)
            showWindow();
    });
    QObject::connect(&tray, &QSystemTrayIcon::messageClicked, window, [&backend, showWindow]() {
        showWindow();
        backend.openUpdateDialog();
    });
    QObject::connect(&backend, &Backend::updateNotificationRequested, &tray,
                     [&tray, icon](const QString &tagName, const QString &releaseNotes) {
        const QString title = QStringLiteral("Доступно обновление Aether %1").arg(tagName);
        const QString body = releaseNotes.trimmed().isEmpty()
            ? QStringLiteral("Нажмите, чтобы скачать и установить обновление.")
            : releaseNotes.trimmed().left(160);
        if (tray.isVisible() && QSystemTrayIcon::supportsMessages()) {
            tray.showMessage(title, body, icon, 8000);
        } else {
            QProcess::startDetached(QStringLiteral("notify-send"),
                                    {QStringLiteral("-a"), QStringLiteral("Aether VPN"), title, body});
        }
    });
    app.setQuitOnLastWindowClosed(false);
    QObject::connect(&app, &QApplication::lastWindowClosed, &app, [] {
        if (!QSystemTrayIcon::isSystemTrayAvailable()) QApplication::quit();
    });
    tray.show();
    return app.exec();
}
