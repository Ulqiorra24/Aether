#pragma once

#include <QElapsedTimer>

#include <QDateTime>
#include <QDesktopServices>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkAccessManager>
#include <QNetworkReply>
#include <QObject>
#include <QProcess>
#include <QSettings>
#include <QTimer>
#include <QUrl>
#include <QVariantList>

class Backend : public QObject {
    Q_OBJECT
    Q_PROPERTY(bool isLoggedIn READ isLoggedIn NOTIFY isLoggedInChanged)
    Q_PROPERTY(QString connectionState READ connectionState NOTIFY connectionStateChanged)
    Q_PROPERTY(bool isConnected READ isConnected NOTIFY connectionStateChanged)
    Q_PROPERTY(QString selectedServer READ selectedServer WRITE setSelectedServer NOTIFY selectedServerChanged)
    Q_PROPERTY(int pingMs READ pingMs NOTIFY pingMsChanged)
    Q_PROPERTY(QString userEmail READ userEmail NOTIFY userInfoChanged)
    Q_PROPERTY(int subExpireDays READ subExpireDays NOTIFY userInfoChanged)
    Q_PROPERTY(bool isSubActive READ isSubActive NOTIFY userInfoChanged)
    Q_PROPERTY(QVariantList newsList READ newsList NOTIFY newsListChanged)
    Q_PROPERTY(QVariantList supportMessages READ supportMessages NOTIFY supportMessagesChanged)
    Q_PROPERTY(int unreadNewsCount READ unreadNewsCount NOTIFY unreadNewsCountChanged)
    Q_PROPERTY(QString uptimeFormatted READ uptimeFormatted NOTIFY uptimeChanged)
    Q_PROPERTY(QVariantList serverList READ serverList NOTIFY serverListChanged)
    Q_PROPERTY(bool isAuthLoading READ isAuthLoading NOTIFY authLoadingChanged)
    Q_PROPERTY(bool isPaymentLoading READ isPaymentLoading NOTIFY paymentLoadingChanged)
    Q_PROPERTY(QString authChallengeId READ authChallengeId NOTIFY authChallengeIdChanged)
    Q_PROPERTY(bool isSmartMode READ isSmartMode WRITE setIsSmartMode NOTIFY isSmartModeChanged)
    Q_PROPERTY(int availableNodesCount READ availableNodesCount NOTIFY serverListChanged)
    Q_PROPERTY(QString appVersion READ appVersion CONSTANT)
    Q_PROPERTY(QString coreVersion READ coreVersion CONSTANT)

    // Auto-Update Properties
    Q_PROPERTY(bool isCheckingUpdate READ isCheckingUpdate NOTIFY updateStateChanged)
    Q_PROPERTY(bool hasAvailableUpdate READ hasAvailableUpdate NOTIFY updateStateChanged)
    Q_PROPERTY(bool hasPendingUpdateBanner READ hasPendingUpdateBanner NOTIFY updateStateChanged)
    Q_PROPERTY(QString latestAvailableTag READ latestAvailableTag NOTIFY updateStateChanged)
    Q_PROPERTY(QString updateTagName READ updateTagName NOTIFY updateStateChanged)
    Q_PROPERTY(QString updateReleaseNotes READ updateReleaseNotes NOTIFY updateStateChanged)
    Q_PROPERTY(bool isDownloadingUpdate READ isDownloadingUpdate NOTIFY updateProgressChanged)
    Q_PROPERTY(QString updateStatusText READ updateStatusText NOTIFY updateProgressChanged)
    Q_PROPERTY(qint64 updateDownloadedBytes READ updateDownloadedBytes NOTIFY updateProgressChanged)
    Q_PROPERTY(qint64 updateTotalBytes READ updateTotalBytes NOTIFY updateProgressChanged)
    Q_PROPERTY(QString updateDownloadError READ updateDownloadError NOTIFY updateProgressChanged)

    // Traffic Speed Properties
    Q_PROPERTY(QString downSpeedStr READ downSpeedStr NOTIFY speedChanged)
    Q_PROPERTY(QString upSpeedStr READ upSpeedStr NOTIFY speedChanged)

    // Settings Properties
    Q_PROPERTY(bool bypassLan READ bypassLan WRITE setBypassLan NOTIFY settingsChanged)
    Q_PROPERTY(bool bypassRu READ bypassRu WRITE setBypassRu NOTIFY settingsChanged)
    Q_PROPERTY(bool killSwitch READ killSwitch WRITE setKillSwitch NOTIFY settingsChanged)
    Q_PROPERTY(bool autoConnect READ autoConnect WRITE setAutoConnect NOTIFY settingsChanged)
    Q_PROPERTY(QString dnsProvider READ dnsProvider WRITE setDnsProvider NOTIFY settingsChanged)

    // Log Categories (Happ / Xray 1:1)
    Q_PROPERTY(QString mainLog READ mainLog NOTIFY logsChanged)
    Q_PROPERTY(QString coreLog READ coreLog NOTIFY logsChanged)
    Q_PROPERTY(QString tunnelLog READ tunnelLog NOTIFY logsChanged)
    Q_PROPERTY(QString subLog READ subLog NOTIFY logsChanged)
    Q_PROPERTY(QString serviceLog READ serviceLog NOTIFY logsChanged)
    Q_PROPERTY(QString pushLog READ pushLog NOTIFY logsChanged)

public:
    explicit Backend(QObject *parent = nullptr);
    ~Backend() override;

    bool isLoggedIn() const { return m_isLoggedIn; }
    QString connectionState() const { return m_connectionState; }
    bool isConnected() const { return m_connectionState == "Connected"; }
    QString selectedServer() const { return m_selectedServer; }
    void setSelectedServer(const QString &server);
    int pingMs() const { return m_pingMs; }
    QString userEmail() const { return m_userEmail; }
    int subExpireDays() const { return m_subExpireDays; }
    bool isSubActive() const { return m_isSubActive; }
    QVariantList newsList() const { return m_newsList; }
    QVariantList supportMessages() const { return m_supportMessages; }
    int unreadNewsCount() const { return m_unreadNewsCount; }
    QString uptimeFormatted() const { return m_uptimeFormatted; }
    QVariantList serverList() const;
    bool isAuthLoading() const { return m_isAuthLoading; }
    bool isPaymentLoading() const { return m_isPaymentLoading; }
    QString authChallengeId() const { return m_authChallengeId; }
    bool isSmartMode() const { return m_isSmartMode; }
    void setIsSmartMode(bool val);
    int availableNodesCount() const { return m_rawNodes.size(); }
    QString appVersion() const;
    QString coreVersion() const;

    bool isCheckingUpdate() const { return m_isCheckingUpdate; }
    bool hasAvailableUpdate() const { return m_hasAvailableUpdate; }
    bool hasPendingUpdateBanner() const { return !m_latestAvailableTag.isEmpty(); }
    QString latestAvailableTag() const { return m_latestAvailableTag; }
    QString updateTagName() const { return m_updateTagName; }
    QString updateReleaseNotes() const { return m_updateReleaseNotes; }
    bool isDownloadingUpdate() const { return m_isDownloadingUpdate; }
    QString updateStatusText() const { return m_updateStatusText; }
    qint64 updateDownloadedBytes() const { return m_updateDownloadedBytes; }
    qint64 updateTotalBytes() const { return m_updateTotalBytes; }
    QString updateDownloadError() const { return m_updateDownloadError; }

    static bool isNewerVersion(const QString &remote, const QString &current);
    static QString pickFastestMirrorUrl(const QString &githubUrl, qint64 githubPingMs, const QString &customUrl, qint64 customPingMs);

    QString downSpeedStr() const { return m_downSpeedStr; }
    QString upSpeedStr() const { return m_upSpeedStr; }

    bool bypassLan() const { return m_bypassLan; }
    void setBypassLan(bool val);
    bool bypassRu() const { return m_bypassRu; }
    void setBypassRu(bool val);
    bool killSwitch() const { return m_killSwitch; }
    void setKillSwitch(bool val);
    bool autoConnect() const { return m_autoConnect; }
    void setAutoConnect(bool val);
    QString dnsProvider() const { return m_dnsProvider; }
    void setDnsProvider(const QString &provider);

    QString mainLog() const { return m_mainLog; }
    QString coreLog() const { return m_coreLog; }
    QString tunnelLog() const { return m_tunnelLog; }
    QString subLog() const { return m_subLog; }
    QString serviceLog() const { return m_serviceLog; }
    QString pushLog() const { return m_pushLog; }

    Q_INVOKABLE void login(const QString &emailOrLogin, const QString &password);
    Q_INVOKABLE void registerUser(const QString &login, const QString &email, const QString &password, const QString &confirmPassword);
    Q_INVOKABLE void loginWithSub(const QString &emailOrLogin, const QString &password, const QString &subId);
    Q_INVOKABLE void confirmCode(const QString &challengeId, const QString &code);
    Q_INVOKABLE void logout();
    Q_INVOKABLE void toggleConnection();
    Q_INVOKABLE void fetchNews();
    Q_INVOKABLE void markNewsRead();
    Q_INVOKABLE void fetchSupportMessages();
    Q_INVOKABLE void sendSupportMessage(const QString &text);
    Q_INVOKABLE void clearSupportChatLocal();
    Q_INVOKABLE void fetchSubscription();
    Q_INVOKABLE void checkTrialAvailable();
    Q_INVOKABLE void claimTrial();
    Q_INVOKABLE void createPaymentUrl(int months, const QString &promoCode, const QString &targetUser);
    Q_INVOKABLE void measurePing();
    Q_INVOKABLE void generateReport();
    Q_INVOKABLE void checkForUpdates(bool manual = false);
    Q_INVOKABLE void downloadAndInstallUpdate();
    Q_INVOKABLE void dismissUpdate();
    Q_INVOKABLE void openUpdateDialog();

signals:
    void isLoggedInChanged();
    void connectionStateChanged();
    void selectedServerChanged();
    void pingMsChanged();
    void userInfoChanged();
    void newsListChanged();
    void supportMessagesChanged();
    void unreadNewsCountChanged();
    void uptimeChanged();
    void speedChanged();
    void serverListChanged();
    void authLoadingChanged();
    void paymentLoadingChanged();
    void authChallengeIdChanged();
    void isSmartModeChanged();
    void settingsChanged();
    void logsChanged();
    void trialCheckResult(bool available);
    void toastRequested(const QString &message);
    void authError(const QString &error);
    void paymentError(const QString &error);
    void updateStateChanged();
    void updateProgressChanged();
    void updateNotificationRequested(const QString &tagName, const QString &releaseNotes);

private slots:
    void onUptimeTick();
    void onSupportPollTick();

private:
    void startVpn();
    void stopVpn();
    bool generateXrayConfig();
    friend class AetherTests;
    bool m_stopping = false;
    int m_connectionGeneration = 0;
    QString m_configPath;
    QString findXrayBinary() const;
    QString supportClearUserKey() const;
    qint64 lastClearedSupportTime() const;
    qint64 lastClearedSupportId() const;
    void applyNews(const QJsonArray &arr);
    void applySupportMessages(const QJsonArray &arr);
    void saveSettings();
    void loadSettings();
    void handleAuthSuccess(const QString &email, const QJsonObject &data);
    void parseSubscriptionContent(const QString &content);
    void appendLog(QString &logStr, const QString &tag, const QString &msg);
    void writeDebugLog(const QString &msg);
    void fetchArchReleaseFallback(bool manual);
    void probeFastestMirror(const QString &tagName, const QString &githubAssetUrl, const QString &releaseNotes, bool manual);
    void extractAndInstallUpdate(const QString &archivePath, const QString &extractDir);
    void runUpdateInstall(const QString &packageRoot, const QString &archivePath, const QString &extractDir);
    void failUpdate(const QString &errorMsg, const QString &archivePath = QString(), const QString &extractDir = QString());

    QNetworkAccessManager m_nam;
    QProcess m_xrayProcess;
    QTimer m_uptimeTimer;
    QTimer m_supportPollTimer;
    QTimer m_updatePollTimer;

    bool m_isLoggedIn = false;
    bool m_isAuthLoading = false;
    bool m_isPaymentLoading = false;
    bool m_isSmartMode = true;
    QString m_authChallengeId = "";
    QString m_connectionState = "Disconnected";
    QString m_selectedServer = "Автовыбор (Быстрейший)";
    int m_pingMs = 34;
    QString m_userEmail = "";
    QString m_userToken = "";
    int m_subExpireDays = 38;
    bool m_isSubActive = true;
    QVariantList m_newsList;
    QVariantList m_supportMessages;
    int m_unreadNewsCount = 0;
    QDateTime m_connectTime;
    void updateTrafficSpeed();
    QElapsedTimer m_trafficTimer;
    quint64 m_tunRxBytes = 0;
    quint64 m_tunTxBytes = 0;
    QString m_uptimeFormatted = "00:00:00";
    QString m_downSpeedStr = "0 Б/с";
    QString m_upSpeedStr = "0 Б/с";
    mutable QString m_coreVersion;
    qint64 m_lastLoggedSupportAdminId = 0;
    int m_lastLoggedNewsCount = -1;
    bool m_serviceSupportLogged = false;

    // Logs
    QString m_mainLog;
    QString m_coreLog;
    QString m_tunnelLog;
    QString m_subLog;
    QString m_serviceLog;
    QString m_pushLog;

    QVariantList m_rawNodes;
    QVariantList m_smartGroupedServers;

    // Settings
    bool m_bypassLan = true;
    bool m_bypassRu = true;
    bool m_killSwitch = true;
    bool m_autoConnect = false;
    QString m_dnsProvider = "AdGuard (Семейный)";

    // Auto-Update state
    bool m_isCheckingUpdate = false;
    bool m_hasAvailableUpdate = false;
    QString m_latestAvailableTag;
    QString m_updateTagName;
    QString m_updateDownloadUrl;
    QString m_updateReleaseNotes;
    bool m_isDownloadingUpdate = false;
    QString m_updateStatusText;
    qint64 m_updateDownloadedBytes = 0;
    qint64 m_updateTotalBytes = 0;
    QString m_updateDownloadError;
};
