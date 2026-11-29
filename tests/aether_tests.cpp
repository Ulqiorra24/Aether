#include <QDir>
#include <QFile>
#include <QSettings>
#include <QTemporaryDir>
#include <QtTest>
#include "backend.h"
#include "vpnconfig.h"
#include "theme.h"
#include "translator.h"

class AetherTests : public QObject {
    Q_OBJECT
    QTemporaryDir isolatedSettings;
    QString uri(const QString &type = "xhttp", const QString &name = "Node") {
        return "vless://11111111-2222-4333-8444-555555555555@example.org:27839?security=reality&pbk=ILzGomKKkZ_3uxkZ1n1oSFXe3nAwl-s956WhRWyunRk&sni=example.org&sid=abcd&type="
               + type + "&path=%2Fvpn%3Fa%3D1&mode=packet-up#" + name;
    }
private slots:
    void initTestCase() {
        QVERIFY(isolatedSettings.isValid());
        // Never clear the user's real Aether login, even when this test runs on the desktop.
        QSettings::setDefaultFormat(QSettings::IniFormat);
        QSettings::setPath(QSettings::NativeFormat, QSettings::UserScope, isolatedSettings.path());
        QSettings::setPath(QSettings::IniFormat, QSettings::UserScope, isolatedSettings.path());
        qputenv("XDG_RUNTIME_DIR", isolatedSettings.path().toUtf8());
        qputenv("AETHER_DISABLE_AUTO_UPDATE", "1");
    }
    void init() {
        QSettings settings("AetherVPN", "LinuxApp");
        QVERIFY(settings.fileName().startsWith(isolatedSettings.path()));
        settings.clear();
    }
    void testInitialBackendState() {
        Backend backend;
        QCOMPARE(backend.connectionState(), QString("Disconnected"));
        QVERIFY(!backend.isLoggedIn());
        QVERIFY(backend.coreLog().isEmpty());
    }
    void testMetadataBase64Subscription() {
        const QByteArray body = (uri() + "\n" + uri("tcp", "Second")).toUtf8();
        const QByteArray wire = "#aether-meta: username=test&email=\n" + body.toBase64();
        QCOMPARE(VpnConfig::decodeSubscription(wire).toUtf8(), body);
        Backend backend;
        backend.parseSubscriptionContent(VpnConfig::decodeSubscription(wire));
        QCOMPARE(backend.availableNodesCount(), 2);
        QCOMPARE(backend.m_rawNodes.first().toMap()["uri"].toString(), QString::fromUtf8(body.split('\n')[0]));
    }
    void testPlainSubscriptionAndGarbage() {
        QCOMPARE(VpnConfig::decodeSubscription("\xef\xbb\xbf#meta\r\n" + uri().toUtf8()), uri());
        QVERIFY(VpnConfig::decodeSubscription("<html>error</html>").isEmpty());
        Backend backend;
        backend.parseSubscriptionContent("garbage\n#metadata\nvless://invalid\n" + uri());
        QCOMPARE(backend.availableNodesCount(), 1);
    }
    void testTransportPreserved() {
        QString error;
        auto out = VpnConfig::vlessOutbound(uri(), &error);
        QVERIFY2(!out.isEmpty(), qPrintable(error));
        auto stream = out["streamSettings"].toObject();
        QCOMPARE(stream["network"].toString(), QString("xhttp"));
        QCOMPARE(stream["xhttpSettings"].toObject()["path"].toString(), QString("/vpn?a=1"));
        QCOMPARE(stream["xhttpSettings"].toObject()["mode"].toString(), QString("packet-up"));
        QCOMPARE(out["settings"].toObject()["vnext"].toArray()[0].toObject()["port"].toInt(), 27839);
    }
    void testExtraAndFlowPreserved() {
        auto input = uri("tcp");
        input.insert(input.indexOf('#'), "&flow=xtls-rprx-vision");
        auto out = VpnConfig::vlessOutbound(input);
        QCOMPARE(out["settings"].toObject()["vnext"].toArray()[0].toObject()["users"].toArray()[0].toObject()["flow"].toString(), QString("xtls-rprx-vision"));
        input = uri();
        input.insert(input.indexOf('#'), "&extra=%7B%22xPaddingBytes%22%3A%22100-1000%22%7D");
        out = VpnConfig::vlessOutbound(input);
        QCOMPARE(out["streamSettings"].toObject()["xhttpSettings"].toObject()["extra"].toObject()["xPaddingBytes"].toString(), QString("100-1000"));
    }
    void testNoFallbackCredentials() {
        QVERIFY(VpnConfig::vlessOutbound("").isEmpty());
        QVERIFY(VpnConfig::vlessOutbound(uri("unsupported")).isEmpty());
        Backend backend;
        QVERIFY(!backend.generateXrayConfig());
    }
    void testCountrySelectsCountryAndNativeRoutes() {
        Backend backend;
        backend.parseSubscriptionContent(uri("tcp", "🇳🇱 vless") + "\n" + uri("xhttp", "🇵🇱 xhttp"));
        backend.setSelectedServer("🇵🇱 Польша");
        QVERIFY(backend.generateXrayConfig());
        QFile file(backend.m_configPath);
        QVERIFY(file.open(QIODevice::ReadOnly));
        const auto config = QJsonDocument::fromJson(file.readAll()).object();
        QCOMPARE(config["outbounds"].toArray()[0].toObject()["streamSettings"].toObject()["network"].toString(), QString("xhttp"));
        const auto tun = config["inbounds"].toArray()[0].toObject()["settings"].toObject();
        QCOMPARE(tun["autoSystemRoutingTable"].toArray(), (QJsonArray{"0.0.0.0/0", "::/0"}));
        QVERIFY(!(file.permissions() & (QFileDevice::ReadGroup | QFileDevice::ReadOther)));
        backend.setSelectedServer("Unknown country");
        QVERIFY(!backend.generateXrayConfig());
    }
    void testCancelledConnectionDoesNotStartLater() {
        Backend backend;
        backend.m_isLoggedIn = true;
        backend.toggleConnection();
        backend.stopVpn();
        QTest::qWait(850);
        QCOMPARE(backend.connectionState(), QString("Disconnected"));
        QCOMPARE(backend.m_xrayProcess.state(), QProcess::NotRunning);
    }
    void testInvalidLogin() {
        Backend backend;
        QSignalSpy errors(&backend, &Backend::authError);
        backend.login("", "");
        QCOMPARE(errors.count(), 1);
        QVERIFY(!backend.isAuthLoading());
    }
    void testThemeDefaults() {
        QTemporaryDir dir;
        Theme theme(dir.path());
        QCOMPARE(theme.accent(), QString("#6C5CE7"));
    }
    void testTranslatorDefaults() {
        QTemporaryDir dir;
        Translator translator(dir.path() + "/language", dir.path());
        QCOMPARE(translator.language(), QString("ru"));
    }
    void testSupportChatClearPersistsAndFiltersOldMessages() {
        auto makeMsg = [](int id, const QString &text, qint64 createdAt, bool isAdmin = false) {
            QJsonObject obj;
            obj["id"] = id;
            obj["message"] = text;
            obj["is_admin"] = isAdmin;
            obj["created_at"] = createdAt;
            return obj;
        };

        const QJsonArray initialServer{
            makeMsg(10, "Old question", 1000, false),
            makeMsg(11, "Old reply", 1005, true)
        };

        {
            Backend backend;
            backend.m_userEmail = "Mika@example.com";
            backend.m_isLoggedIn = true;
            backend.applySupportMessages(initialServer);
            QCOMPARE(backend.supportMessages().size(), 2);

            QSignalSpy toastSpy(&backend, &Backend::toastRequested);
            backend.clearSupportChatLocal();
            QCOMPARE(backend.supportMessages().size(), 0);
            QCOMPARE(toastSpy.count(), 1);

            // Simulated polling tick returning the same server history keeps chat empty.
            backend.applySupportMessages(initialServer);
            QCOMPARE(backend.supportMessages().size(), 0);
        }

        // Persisted across restart and logout/relogin.
        {
            Backend restarted;
            restarted.m_userEmail = "mika@example.com";
            restarted.m_isLoggedIn = true;
            restarted.applySupportMessages(initialServer);
            QCOMPARE(restarted.supportMessages().size(), 0);

            restarted.logout();
            restarted.m_userEmail = "mika@example.com";
            restarted.m_isLoggedIn = true;

            QJsonArray withNew = initialServer;
            withNew.append(makeMsg(12, "New question in same second", 1005, false));
            withNew.append(makeMsg(13, "New reply later", 1020, true));
            restarted.applySupportMessages(withNew);

            QCOMPARE(restarted.supportMessages().size(), 2);
            QCOMPARE(restarted.supportMessages()[0].toMap()["text"].toString(), QString("New question in same second"));
            QCOMPARE(restarted.supportMessages()[1].toMap()["text"].toString(), QString("New reply later"));
        }
    }
    void testVersionInfoExposed() {
        Backend backend;
        QCOMPARE(backend.appVersion(), QStringLiteral(AETHER_APP_VERSION));
        QVERIFY(backend.coreVersion().startsWith("Xray-core v"));
    }
    void testNewsReadPersistsAcrossRestart() {
        auto makeNews = [](int id, const QString &title) {
            QJsonObject obj;
            obj["id"] = id;
            obj["title"] = title;
            obj["text"] = "Body " + title;
            obj["created_at"] = 1795890000 + id;
            return obj;
        };

        const QJsonArray initialNews{
            makeNews(1, "First"),
            makeNews(2, "Second")
        };

        {
            Backend backend;
            backend.applyNews(initialNews);
            QCOMPARE(backend.unreadNewsCount(), 2);

            backend.markNewsRead();
            QCOMPARE(backend.unreadNewsCount(), 0);
        }

        // Reopening app with same news keeps badge at 0.
        {
            Backend restarted;
            restarted.applyNews(initialNews);
            QCOMPARE(restarted.unreadNewsCount(), 0);

            // Adding a new news item triggers badge = 1.
            QJsonArray updatedNews = initialNews;
            updatedNews.append(makeNews(3, "Third"));
            restarted.applyNews(updatedNews);
            QCOMPARE(restarted.unreadNewsCount(), 1);
        }
    }
    void testLogCategoriesPopulatedAndCapped() {
        Backend backend;
        QVERIFY(!backend.mainLog().isEmpty());
        QVERIFY(!backend.serviceLog().isEmpty());
        QVERIFY(backend.coreLog().isEmpty());

        backend.parseSubscriptionContent(uri("xhttp", "🇵🇱 Node1"));
        backend.setSelectedServer("🇵🇱 Польша");
        QVERIFY(backend.generateXrayConfig());
        QVERIFY(!backend.tunnelLog().isEmpty());

        emit backend.toastRequested("Тест пуш-лога");
        QVERIFY(backend.pushLog().contains("Тест пуш-лога"));

        QString buf;
        for (int i = 0; i < 1200; ++i) {
            backend.appendLog(buf, "TEST", QString("Line %1 0123456789abcdef0123456789abcdef").arg(i));
        }
        QVERIFY(buf.size() <= 45000);
        QVERIFY(buf.contains("Line 1199"));
        QVERIFY(!buf.contains("Line 0 "));
    }
    void testUpdateVersionComparisonAndMirrorSelection() {
        QVERIFY(Backend::isNewerVersion("v0.2", "0.1"));
        QVERIFY(Backend::isNewerVersion("0.10", "0.2"));
        QVERIFY(Backend::isNewerVersion("1.0.0", "0.9.9"));
        QVERIFY(!Backend::isNewerVersion("v0.1", "0.1"));
        QVERIFY(!Backend::isNewerVersion("0.1", "0.2"));
        QVERIFY(!Backend::isNewerVersion("0.1.0", "0.1"));

        const QString gh = "https://github.com/Ulqiorra24/Aether-Arch/releases/download/v0.2/aether-arch-x86_64.tar.gz";
        const QString custom = "https://app.mikaela-go.ru/download/arch";
        QCOMPARE(Backend::pickFastestMirrorUrl(gh, 120, custom, 80), custom);
        QCOMPARE(Backend::pickFastestMirrorUrl(gh, 80, custom, 80), custom);
        QCOMPARE(Backend::pickFastestMirrorUrl(gh, 40, custom, 150), gh);
        QCOMPARE(Backend::pickFastestMirrorUrl(gh, 40, custom, -1), gh);
        QCOMPARE(Backend::pickFastestMirrorUrl(gh, -1, custom, 150), custom);
        QCOMPARE(Backend::pickFastestMirrorUrl(gh, -1, custom, -1), custom);

        // Banner stays hidden when no update is pending; stays visible after dismissUpdate().
        Backend backend;
        QVERIFY(!backend.hasPendingUpdateBanner());
        QVERIFY(!backend.hasAvailableUpdate());
        backend.m_latestAvailableTag = "v0.3";
        backend.m_updateTagName = "v0.3";
        backend.m_updateDownloadUrl = custom;
        backend.m_hasAvailableUpdate = true;
        QVERIFY(backend.hasPendingUpdateBanner());
        QVERIFY(backend.hasAvailableUpdate());

        backend.dismissUpdate();
        QVERIFY(!backend.hasAvailableUpdate());
        QVERIFY(backend.hasPendingUpdateBanner());

        backend.openUpdateDialog();
        QVERIFY(backend.hasAvailableUpdate());
    }
    void testUpdateDomainsBypassVpnEvenWhenBypassRuDisabled() {
        Backend backend;
        backend.parseSubscriptionContent(uri("xhttp", "🇵🇱 Node1"));
        backend.setSelectedServer("🇵🇱 Польша");
        backend.setBypassRu(false);
        QVERIFY(backend.generateXrayConfig());

        QFile file(backend.m_configPath);
        QVERIFY(file.open(QIODevice::ReadOnly));
        const auto config = QJsonDocument::fromJson(file.readAll()).object();
        const auto rules = config["routing"].toObject()["rules"].toArray();

        QStringList directDomains;
        for (const auto &r : rules) {
            const auto obj = r.toObject();
            if (obj["outboundTag"].toString() == "direct") {
                for (const auto &d : obj["domain"].toArray()) {
                    directDomains.append(d.toString());
                }
            }
        }
        QVERIFY(directDomains.contains("domain:mikaela-go.ru"));
        QVERIFY(directDomains.contains("domain:app.mikaela-go.ru"));
        QVERIFY(directDomains.contains("domain:github.com"));
        QVERIFY(directDomains.contains("domain:githubusercontent.com"));
        QVERIFY(directDomains.contains("domain:objects.githubusercontent.com"));
        QVERIFY(directDomains.contains("domain:release-assets.githubusercontent.com"));
    }
    void testMainQmlUsesValidJsTrimNotTrimmed() {
        QString qmlPath = QFINDTESTDATA("../src/Main.qml");
        if (qmlPath.isEmpty()) qmlPath = QStringLiteral("../../src/Main.qml");
        QFile qmlFile(qmlPath);
        QVERIFY(qmlFile.open(QIODevice::ReadOnly | QIODevice::Text));
        const QString src = QString::fromUtf8(qmlFile.readAll());
        QVERIFY(!src.contains(".trimmed("));
        QVERIFY(src.contains(".trim()"));
    }
};
QTEST_MAIN(AetherTests)
#include "aether_tests.moc"
