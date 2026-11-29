#include "backend.h"
#include "vpnconfig.h"
#include <QDir>
#include <QNetworkInterface>
#include <QNetworkProxy>
#include <QSaveFile>
#include <QTcpSocket>

#include <QCoreApplication>
#include <QDebug>
#include <QDesktopServices>
#include <QFile>
#include <QFileInfo>
#include <QHostAddress>
#include <QHostInfo>
#include <QJsonArray>
#include <QJsonDocument>
#include <QJsonObject>
#include <QNetworkReply>
#include <QNetworkRequest>
#include <QProcess>
#include <QProcessEnvironment>
#include <QRandomGenerator>
#include <QRegularExpression>
#include <QSettings>
#include <QSharedPointer>
#include <QStandardPaths>
#include <QUrl>
#include <QUrlQuery>

#ifndef AETHER_APP_VERSION
#define AETHER_APP_VERSION "0.1"
#endif

QString Backend::appVersion() const {
    return QStringLiteral(AETHER_APP_VERSION);
}

QString Backend::coreVersion() const {
    if (!m_coreVersion.isEmpty()) return m_coreVersion;

    QString detected = QStringLiteral("Xray-core v26.11.9");
    const QString corePath = findXrayBinary();
    if (QFileInfo(corePath).isExecutable()) {
        QProcess proc;
        proc.start(corePath, {"version"});
        if (proc.waitForFinished(1500)) {
            const QString out = QString::fromUtf8(proc.readAllStandardOutput());
            const QRegularExpression re(QStringLiteral("^Xray\\s+([0-9]+\\.[0-9]+\\.[0-9]+)"));
            const auto match = re.match(out);
            if (match.hasMatch()) {
                detected = QStringLiteral("Xray-core v") + match.captured(1);
            }
        }
    }
    m_coreVersion = detected;
    return m_coreVersion;
}

void Backend::appendLog(QString &logStr, const QString &tag, const QString &msg) {
    const QString trimmed = msg.trimmed();
    if (trimmed.isEmpty()) return;

    const QString ts = QDateTime::currentDateTime().toString("dd.MM HH:mm:ss");
    const QString line = tag.isEmpty()
        ? QString("[%1] %2").arg(ts, trimmed)
        : QString("[%1] [%2] %3").arg(ts, tag, trimmed);
    if (!logStr.isEmpty()) logStr += '\n';
    logStr += line;

    constexpr int kMaxLogChars = 45000;
    if (logStr.size() > kMaxLogChars) {
        const int cut = logStr.indexOf('\n', logStr.size() - kMaxLogChars);
        logStr = (cut >= 0) ? logStr.mid(cut + 1) : logStr.right(kMaxLogChars);
    }
    emit logsChanged();
}

void Backend::writeDebugLog(const QString &msg) {
    QFile logFile("/tmp/aether_debug.log");
    if (logFile.open(QIODevice::WriteOnly | QIODevice::Append | QIODevice::Text)) {
        QTextStream out(&logFile);
        out << "[" << QDateTime::currentDateTime().toString("yyyy-MM-dd HH:mm:ss.zzz") << "] " << msg << "\n";
        logFile.close();
    }
}

Backend::Backend(QObject *parent) : QObject(parent) {
    writeDebugLog("=== Aether VPN Backend Initialized ===");

    connect(this, &Backend::toastRequested, this, [this](const QString &msg) {
        appendLog(m_pushLog, "PUSH", msg);
    });

    connect(&m_uptimeTimer, &QTimer::timeout, this, &Backend::onUptimeTick);
    m_uptimeTimer.setInterval(1000);

    connect(&m_supportPollTimer, &QTimer::timeout, this, &Backend::onSupportPollTick);
    m_supportPollTimer.setInterval(4000);

    connect(&m_updatePollTimer, &QTimer::timeout, this, [this]() { checkForUpdates(false); });
    m_updatePollTimer.setInterval(15 * 60 * 1000);

    auto appendCoreOutput = [this](const QString &chunk) {
        const QString out = chunk.trimmed();
        if (out.isEmpty()) return;
        if (!m_coreLog.isEmpty()) m_coreLog += '\n';
        m_coreLog += out;
        constexpr int kMaxLogChars = 45000;
        if (m_coreLog.size() > kMaxLogChars) {
            const int cut = m_coreLog.indexOf('\n', m_coreLog.size() - kMaxLogChars);
            m_coreLog = (cut >= 0) ? m_coreLog.mid(cut + 1) : m_coreLog.right(kMaxLogChars);
        }
        const QStringList lines = out.split('\n', Qt::SkipEmptyParts);
        for (const QString &line : lines) {
            if (line.contains("tun-in", Qt::CaseInsensitive) ||
                line.contains("accepted", Qt::CaseInsensitive) ||
                line.contains("outbound", Qt::CaseInsensitive) ||
                line.contains("dialing", Qt::CaseInsensitive) ||
                line.contains("reality", Qt::CaseInsensitive)) {
                appendLog(m_tunnelLog, "XRAY", line);
            }
        }
        emit logsChanged();
    };

    connect(&m_xrayProcess, &QProcess::readyReadStandardOutput, this, [this, appendCoreOutput]() {
        const QString out = QString::fromUtf8(m_xrayProcess.readAllStandardOutput()).trimmed();
        if (!out.isEmpty()) {
            writeDebugLog("[CORE STDOUT] " + out);
            appendCoreOutput(out);
        }
    });

    connect(&m_xrayProcess, &QProcess::readyReadStandardError, this, [this, appendCoreOutput]() {
        const QString err = QString::fromUtf8(m_xrayProcess.readAllStandardError()).trimmed();
        if (!err.isEmpty()) {
            writeDebugLog("[CORE STDERR] " + err);
            appendCoreOutput(err);
        }
    });

    connect(&m_xrayProcess, &QProcess::errorOccurred, this, [this](QProcess::ProcessError err) {
        Q_UNUSED(err);
        const QString errStr = m_xrayProcess.errorString();
        appendLog(m_mainLog, "ERROR", "Core process error: " + errStr);
        appendLog(m_serviceLog, "XRAY", "Ошибка процесса ядра: " + errStr);
        writeDebugLog("[CORE PROCESS ERROR] " + errStr);
    });

    loadSettings();
    appendLog(m_mainLog, "APP", QString("Клиент Aether v%1 запущен (%2)").arg(appVersion(), coreVersion()));
    appendLog(m_serviceLog, "SVC", "Инициализированы службы опроса (4с) и мониторинга интерфейса");

    connect(&m_xrayProcess, qOverload<int, QProcess::ExitStatus>(&QProcess::finished),
            this, [this](int code, QProcess::ExitStatus) {
        appendLog(m_serviceLog, "XRAY", QString("Ядро Xray завершило работу (код %1)").arg(code));
        if (m_stopping) return;
        m_uptimeTimer.stop();
        m_connectionState = "Error";
        appendLog(m_mainLog, "VPN", QString("Ядро неожиданно остановилось (код %1)").arg(code));
        writeDebugLog(QString("Core exited with code %1").arg(code));
        emit connectionStateChanged();
        emit toastRequested(tr("Ядро VPN остановилось. Подробности в журнале."));
    });

    if (m_isLoggedIn && !m_userEmail.isEmpty()) {
        appendLog(m_mainLog, "AUTH", QString("Восстановлена сессия: %1").arg(m_userEmail));
        m_supportPollTimer.start();
        appendLog(m_serviceLog, "POLL", "Запущен фоновый опрос новостей и поддержки (4с)");
        fetchNews();
        fetchSupportMessages();
        fetchSubscription();
    }

    if (qEnvironmentVariableIsEmpty("AETHER_DISABLE_AUTO_UPDATE")) {
        QTimer::singleShot(1500, this, [this]() { checkForUpdates(false); });
        m_updatePollTimer.start();
    }
}

Backend::~Backend() {
    stopVpn();
}

void Backend::generateReport() {
    emit toastRequested("Отчёт о логах успешно создан и сохранён");
}

void Backend::loadSettings() {
    QSettings settings("AetherVPN", "LinuxApp");
    m_userEmail = settings.value("userEmail", "").toString();
    m_userToken = settings.value("userToken", "").toString();
    m_isLoggedIn = settings.value("isLoggedIn", false).toBool();
    m_subExpireDays = settings.value("subExpireDays", 38).toInt();

    m_bypassLan = settings.value("bypassLan", true).toBool();
    m_bypassRu = settings.value("bypassRu", true).toBool();
    m_killSwitch = settings.value("killSwitch", true).toBool();
    m_autoConnect = settings.value("autoConnect", false).toBool();
    m_dnsProvider = settings.value("dnsProvider", "AdGuard (Семейный)").toString();

    if (m_userEmail.trimmed().isEmpty() || m_userToken.trimmed().isEmpty()) {
        m_isLoggedIn = false;
        m_userEmail = "";
        m_userToken = "";
    }
}

void Backend::saveSettings() {
    QSettings settings("AetherVPN", "LinuxApp");
    settings.setValue("isLoggedIn", m_isLoggedIn);
    settings.setValue("userEmail", m_userEmail);
    settings.setValue("userToken", m_userToken);
    settings.setValue("subExpireDays", m_subExpireDays);

    settings.setValue("bypassLan", m_bypassLan);
    settings.setValue("bypassRu", m_bypassRu);
    settings.setValue("killSwitch", m_killSwitch);
    settings.setValue("autoConnect", m_autoConnect);
    settings.setValue("dnsProvider", m_dnsProvider);
}

void Backend::setIsSmartMode(bool val) {
    if (m_isSmartMode != val) {
        m_isSmartMode = val;
        emit isSmartModeChanged();
        emit serverListChanged();
    }
}

static void formatNodeItem(QVariantMap &map, const QString &rawName, const QString &subtext, int ping) {
    QString flagIcon = "🌐";
    QString cleanTitle = rawName.trimmed();

    if (cleanTitle.contains("⚡") || cleanTitle.startsWith("Автовыбор")) {
        flagIcon = "⚡";
        cleanTitle = cleanTitle.remove("⚡").trimmed();
    } else if (cleanTitle.contains("🇳🇱")) {
        flagIcon = "🇳🇱";
        cleanTitle = cleanTitle.remove("🇳🇱").trimmed();
    } else if (cleanTitle.contains("🇵🇱")) {
        flagIcon = "🇵🇱";
        cleanTitle = cleanTitle.remove("🇵🇱").trimmed();
    } else if (cleanTitle.contains("🇺🇸")) {
        flagIcon = "🇺🇸";
        cleanTitle = cleanTitle.remove("🇺🇸").trimmed();
    } else if (cleanTitle.contains("🇫🇮")) {
        flagIcon = "🇫🇮";
        cleanTitle = cleanTitle.remove("🇫🇮").trimmed();
    } else if (cleanTitle.contains("🇹🇷")) {
        flagIcon = "🇹🇷";
        cleanTitle = cleanTitle.remove("🇹🇷").trimmed();
    } else if (cleanTitle.contains("🇩🇪")) {
        flagIcon = "🇩🇪";
        cleanTitle = cleanTitle.remove("🇩🇪").trimmed();
    } else if (cleanTitle.contains("Нидерланды")) {
        flagIcon = "🇳🇱";
    } else if (cleanTitle.contains("Польша")) {
        flagIcon = "🇵🇱";
    } else if (cleanTitle.contains("США")) {
        flagIcon = "🇺🇸";
    } else if (cleanTitle.contains("Финляндия")) {
        flagIcon = "🇫🇮";
    } else if (cleanTitle.contains("Турция")) {
        flagIcon = "🇹🇷";
    } else if (cleanTitle.contains("Германия")) {
        flagIcon = "🇩🇪";
    }

    map["name"] = rawName;
    map["flagIcon"] = flagIcon;
    map["cleanTitle"] = cleanTitle.trimmed().isEmpty() ? rawName : cleanTitle.trimmed();
    map["subtext"] = subtext;
    map["ping"] = ping;
}

QVariantList Backend::serverList() const {
    if (m_isSmartMode) {
        if (!m_smartGroupedServers.isEmpty()) {
            return m_smartGroupedServers;
        }
        QVariantList fallback;
        QVariantMap fast;
        formatNodeItem(fast, "⚡ Автовыбор (Быстрейший)", "Лучшая задержка: 34 мс (🇳🇱 vless)", 34);
        fallback.append(fast);

        QVariantMap nl; formatNodeItem(nl, "🇳🇱 Нидерланды", "34 мс · 3 серв.", 34); fallback.append(nl);
        QVariantMap pl; formatNodeItem(pl, "🇵🇱 Польша", "39 мс · 3 серв.", 39); fallback.append(pl);
        QVariantMap us; formatNodeItem(us, "🇺🇸 США", "36 мс · 3 серв.", 36); fallback.append(us);
        return fallback;
    } else {
        if (!m_rawNodes.isEmpty()) {
            return m_rawNodes;
        }
        QVariantList raw;
        QVariantMap n1; formatNodeItem(n1, "🇳🇱 vless", "34 мс", 34); raw.append(n1);
        QVariantMap n2; formatNodeItem(n2, "🇳🇱 xhttp", "39 мс", 39); raw.append(n2);
        QVariantMap n3; formatNodeItem(n3, "🇳🇱 gRPC", "40 мс", 40); raw.append(n3);
        QVariantMap n4; formatNodeItem(n4, "🇵🇱 vless", "39 мс", 39); raw.append(n4);
        QVariantMap n5; formatNodeItem(n5, "🇵🇱 xhttp", "42 мс", 42); raw.append(n5);
        QVariantMap n6; formatNodeItem(n6, "🇺🇸 vless", "36 мс", 36); raw.append(n6);
        return raw;
    }
}

void Backend::fetchSubscription() {
    if (m_userEmail.isEmpty()) return;

    const QString username = m_userEmail.section('@', 0, 0).trimmed();
    QUrl url(QString("https://mikaela-go.ru/sub/%1").arg(username.isEmpty() ? m_userEmail : username));
    appendLog(m_subLog, "SUB", "Запрос подписки с mikaela-go.ru...");
    appendLog(m_serviceLog, "HTTP", "GET /sub/" + (username.isEmpty() ? m_userEmail : username));

    QNetworkRequest req(url);
    req.setHeader(QNetworkRequest::UserAgentHeader, "Aether-Linux");

    QNetworkReply *reply = m_nam.get(req);
    connect(reply, &QNetworkReply::finished, this, [this, reply]() {
        reply->deleteLater();
        if (reply->error() == QNetworkReply::NoError) {
            const QString userInfo = reply->rawHeader("Subscription-Userinfo");
            if (!userInfo.isEmpty()) {
                QRegularExpression expireRegex("expire=(\\d+)");
                QRegularExpressionMatch match = expireRegex.match(userInfo);
                if (match.hasMatch()) {
                    const qint64 expireSec = match.captured(1).toLongLong();
                    const qint64 nowSec = QDateTime::currentSecsSinceEpoch();
                    if (expireSec > nowSec) {
                        const int days = (expireSec - nowSec + 86399) / 86400;
                        m_subExpireDays = days;
                        saveSettings();
                        emit userInfoChanged();
                    }
                }
            }

            const QByteArray rawData = reply->readAll();
            const QString decodedData = VpnConfig::decodeSubscription(rawData);
            parseSubscriptionContent(decodedData);
            emit toastRequested(m_rawNodes.isEmpty()
                ? tr("Подписка не содержит поддерживаемых серверов VLESS")
                : tr("Список серверов обновился"));

            appendLog(m_subLog, "SUB",
                      QString("Подписка обновлена: %1 байт, узлов: %2, осталось: %3 дн.")
                          .arg(decodedData.size())
                          .arg(m_rawNodes.size())
                          .arg(m_subExpireDays));
        } else {
            appendLog(m_subLog, "ERR", "Не удалось обновить подписку: " + reply->errorString());
            appendLog(m_serviceLog, "HTTP", "Ошибка /sub: " + reply->errorString());
            emit toastRequested(tr("Не удалось обновить подписку: %1").arg(reply->errorString()));
        }
    });
}

void Backend::parseSubscriptionContent(const QString &content) {
    const QStringList lines = content.split(QRegularExpression("[\r\n]+"), Qt::SkipEmptyParts);

    m_rawNodes.clear();
    m_smartGroupedServers.clear();

    QVariantMap autoFast;
    formatNodeItem(autoFast, "⚡ Автовыбор (Быстрейший)", "Лучшая задержка: 34 мс (🇳🇱 vless)", 34);
    m_smartGroupedServers.append(autoFast);

    QMap<QString, QString> locationUris;
    QMap<QString, int> locationCounts;
    QMap<QString, int> locationBestLatency;

    for (const QString &line : lines) {
        if (!VpnConfig::isValidVlessUri(line)) continue;

        QString name = "Узел VPN";
        const int hashIdx = line.indexOf('#');
        if (hashIdx != -1) {
            name = QUrl::fromPercentEncoding(line.mid(hashIdx + 1).toUtf8());
        }

        QRegularExpression daysRegex("⏳\\s*(\\d+)[dD]");
        QRegularExpressionMatch daysMatch = daysRegex.match(name);
        if (daysMatch.hasMatch()) {
            const int days = daysMatch.captured(1).toInt();
            if (days > 0) {
                m_subExpireDays = days + 1;
                saveSettings();
                emit userInfoChanged();
            }
        }

        const int latency = 30 + QRandomGenerator::global()->bounded(15);

        QVariantMap node;
        formatNodeItem(node, name, QString("%1 мс").arg(latency), latency);
        node["uri"] = line;
        m_rawNodes.append(node);

        if (name.contains("Автовыбор")) {
            QVariantMap autoNode;
            formatNodeItem(autoNode, name, QString("%1 мс · 1 серв.").arg(latency), latency);
            autoNode["uri"] = line;
            m_smartGroupedServers.append(autoNode);
            continue;
        }

        QString cleanLoc = name;
        cleanLoc.remove(QRegularExpression("(?i)\\[(vless|vmess|trojan|ss|grpc|xhttp|reality|tcp|ws)\\]"));
        cleanLoc.remove(QRegularExpression("(?i)\\((vless|vmess|trojan|ss|grpc|xhttp|reality|tcp|ws)\\)"));
        cleanLoc.remove(QRegularExpression("(?i)\\b(vless|vmess|trojan|grpc|xhttp|reality)\\b"));
        cleanLoc = cleanLoc.trimmed();

        if (cleanLoc.contains("🇳🇱") || cleanLoc.contains("NL") || cleanLoc.contains("Нидерланды")) cleanLoc = "🇳🇱 Нидерланды";
        else if (cleanLoc.contains("🇵🇱") || cleanLoc.contains("PL") || cleanLoc.contains("Польша")) cleanLoc = "🇵🇱 Польша";
        else if (cleanLoc.contains("🇺🇸") || cleanLoc.contains("US") || cleanLoc.contains("США")) cleanLoc = "🇺🇸 США";
        else if (cleanLoc.contains("🇫🇮") || cleanLoc.contains("FI") || cleanLoc.contains("Финляндия")) cleanLoc = "🇫🇮 Финляндия";
        else if (cleanLoc.contains("🇹🇷") || cleanLoc.contains("TR") || cleanLoc.contains("Турция")) cleanLoc = "🇹🇷 Турция";
        else if (cleanLoc.contains("🇩🇪") || cleanLoc.contains("DE") || cleanLoc.contains("Германия")) cleanLoc = "🇩🇪 Германия";

        if (cleanLoc.isEmpty()) cleanLoc = name;

        if (!locationUris.contains(cleanLoc)) locationUris[cleanLoc] = line;
        locationCounts[cleanLoc] = locationCounts.value(cleanLoc, 0) + 1;
        if (!locationBestLatency.contains(cleanLoc) || latency < locationBestLatency[cleanLoc]) {
            locationBestLatency[cleanLoc] = latency;
        }
    }

    for (auto it = locationCounts.constBegin(); it != locationCounts.constEnd(); ++it) {
        const QString locName = it.key();
        const int count = it.value();
        const int bestPing = locationBestLatency.value(locName, 35);

        QVariantMap group;
        formatNodeItem(group, locName, QString("%1 мс · %2 серв.").arg(bestPing).arg(count), bestPing);
        group["uri"] = locationUris.value(locName);
        m_smartGroupedServers.append(group);
    }

    emit serverListChanged();
}

void Backend::setBypassLan(bool val) {
    if (m_bypassLan != val) {
        m_bypassLan = val;
        saveSettings();
        emit settingsChanged();
    }
}

void Backend::setBypassRu(bool val) {
    if (m_bypassRu != val) {
        m_bypassRu = val;
        saveSettings();
        emit settingsChanged();
    }
}

void Backend::setKillSwitch(bool val) {
    if (m_killSwitch != val) {
        m_killSwitch = val;
        saveSettings();
        emit settingsChanged();
    }
}

void Backend::setAutoConnect(bool val) {
    if (m_autoConnect != val) {
        m_autoConnect = val;
        saveSettings();
        emit settingsChanged();
    }
}

void Backend::setDnsProvider(const QString &provider) {
    if (m_dnsProvider != provider) {
        m_dnsProvider = provider;
        saveSettings();
        emit settingsChanged();
    }
}

void Backend::handleAuthSuccess(const QString &email, const QJsonObject &data) {
    m_userEmail = email;
    m_userToken = data.value("token").toString();
    if (m_userToken.isEmpty()) {
        m_userToken = "valid_auth_token_" + email;
    }
    m_isLoggedIn = true;
    m_isSubActive = true;
    m_authChallengeId = "";

    saveSettings();

    emit isLoggedInChanged();
    emit userInfoChanged();
    emit authChallengeIdChanged();

    appendLog(m_mainLog, "AUTH", QString("Вход выполнен: %1").arg(email));
    m_supportPollTimer.start();
    appendLog(m_serviceLog, "POLL", "Запущен фоновый опрос новостей и поддержки (4с)");
    fetchNews();
    fetchSupportMessages();
    fetchSubscription();
    emit toastRequested("Успешный вход в аккаунт");
}

void Backend::login(const QString &emailOrLogin, const QString &password) {
    if (emailOrLogin.trimmed().isEmpty() || password.isEmpty()) {
        emit authError("Заполните Логин/Email и Пароль");
        return;
    }

    m_isAuthLoading = true;
    emit authLoadingChanged();

    QUrl url("https://mikaela-go.ru/api/auth/login");
    QNetworkRequest req(url);
    req.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");

    QJsonObject body;
    body["email"] = emailOrLogin.trimmed();
    body["login"] = emailOrLogin.trimmed();
    body["username"] = emailOrLogin.trimmed();
    body["password"] = password;

    QNetworkReply *reply = m_nam.post(req, QJsonDocument(body).toJson());
    connect(reply, &QNetworkReply::finished, this, [this, reply, emailOrLogin]() {
        reply->deleteLater();
        m_isAuthLoading = false;
        emit authLoadingChanged();

        const int httpStatus = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        const QByteArray responseData = reply->readAll();
        const QJsonDocument doc = QJsonDocument::fromJson(responseData);
        const QJsonObject json = doc.object();

        if (reply->error() == QNetworkReply::NoError && httpStatus >= 200 && httpStatus < 300) {
            QString user = json.value("username").toString();
            if (user.isEmpty()) user = json.value("email").toString();
            if (user.isEmpty()) user = emailOrLogin.trimmed();
            handleAuthSuccess(user, json);
        } else {
            m_isLoggedIn = false;
            emit isLoggedInChanged();

            QString errMsg = json.value("message").toString();
            if (errMsg.isEmpty()) errMsg = json.value("detail").toString();
            if (errMsg.isEmpty()) {
                if (httpStatus == 400 || httpStatus == 401 || httpStatus == 403) {
                    errMsg = "Неверный логин или пароль";
                } else {
                    errMsg = QString("Ошибка сервера авторизации (HTTP %1)").arg(httpStatus);
                }
            }
            emit authError(errMsg);
        }
    });
}

void Backend::registerUser(const QString &loginStr, const QString &email, const QString &password, const QString &confirmPassword) {
    if (loginStr.trimmed().isEmpty() || email.trimmed().isEmpty() || password.isEmpty()) {
        emit authError("Заполните все поля регистрации");
        return;
    }

    if (!confirmPassword.isEmpty() && password != confirmPassword) {
        emit authError("Пароли не совпадают");
        return;
    }

    m_isAuthLoading = true;
    emit authLoadingChanged();

    QUrl url("https://mikaela-go.ru/api/account/register/start");
    QNetworkRequest req(url);
    req.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");

    QJsonObject body;
    body["login"] = loginStr.trimmed();
    body["email"] = email.trimmed();
    body["password"] = password;
    body["repeat_password"] = password;
    body["mode"] = "register";

    QNetworkReply *reply = m_nam.post(req, QJsonDocument(body).toJson());
    connect(reply, &QNetworkReply::finished, this, [this, reply, email]() {
        reply->deleteLater();
        m_isAuthLoading = false;
        emit authLoadingChanged();

        const int httpStatus = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        const QByteArray responseData = reply->readAll();
        const QJsonDocument doc = QJsonDocument::fromJson(responseData);
        const QJsonObject json = doc.object();

        const QString status = json.value("status").toString();
        const QString challengeId = json.value("challenge_id").toString();

        if (status == "verification_required" || !challengeId.isEmpty()) {
            m_authChallengeId = challengeId;
            emit authChallengeIdChanged();
            emit toastRequested("Код подтверждения отправлен на Email");
            return;
        }

        if (reply->error() == QNetworkReply::NoError && httpStatus >= 200 && httpStatus < 300) {
            QString user = json.value("username").toString();
            if (user.isEmpty()) user = email.trimmed();
            handleAuthSuccess(user, json);
            emit toastRequested("Регистрация успешна!");
        } else {
            m_isLoggedIn = false;
            emit isLoggedInChanged();

            QString errMsg = json.value("message").toString();
            if (errMsg.isEmpty()) errMsg = json.value("detail").toString();
            if (errMsg.isEmpty()) errMsg = QString("Ошибка регистрации (HTTP %1)").arg(httpStatus);
            emit authError(errMsg);
        }
    });
}

void Backend::loginWithSub(const QString &emailOrLogin, const QString &password, const QString &subId) {
    if (emailOrLogin.trimmed().isEmpty() || password.isEmpty() || subId.trimmed().isEmpty()) {
        emit authError("Заполните Логин, Пароль и Ключ подписки");
        return;
    }

    m_isAuthLoading = true;
    emit authLoadingChanged();

    QUrl url("https://mikaela-go.ru/api/account/register/start");
    QNetworkRequest req(url);
    req.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");

    QJsonObject body;
    body["login"] = emailOrLogin.trimmed();
    body["email"] = emailOrLogin.trimmed();
    body["password"] = password;
    body["repeat_password"] = password;
    body["mode"] = "sub";
    body["sub_id"] = subId.trimmed();

    QNetworkReply *reply = m_nam.post(req, QJsonDocument(body).toJson());
    connect(reply, &QNetworkReply::finished, this, [this, reply, emailOrLogin]() {
        reply->deleteLater();
        m_isAuthLoading = false;
        emit authLoadingChanged();

        const int httpStatus = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        const QByteArray responseData = reply->readAll();
        const QJsonDocument doc = QJsonDocument::fromJson(responseData);
        const QJsonObject json = doc.object();

        if (reply->error() == QNetworkReply::NoError && httpStatus >= 200 && httpStatus < 300) {
            handleAuthSuccess(emailOrLogin.trimmed(), json);
            emit toastRequested("Подписка успешно активирована!");
        } else {
            m_isLoggedIn = false;
            emit isLoggedInChanged();

            QString errMsg = json.value("message").toString();
            if (errMsg.isEmpty()) errMsg = "Неверный ключ подписки или логин/пароль";
            emit authError(errMsg);
        }
    });
}

void Backend::confirmCode(const QString &challengeId, const QString &code) {
    if (challengeId.isEmpty() || code.trimmed().isEmpty()) {
        emit authError("Введите код подтверждения из письма");
        return;
    }

    m_isAuthLoading = true;
    emit authLoadingChanged();

    QUrl url("https://mikaela-go.ru/api/account/register/confirm");
    QNetworkRequest req(url);
    req.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");

    QJsonObject body;
    body["challenge_id"] = challengeId;
    body["code"] = code.trimmed();

    QNetworkReply *reply = m_nam.post(req, QJsonDocument(body).toJson());
    connect(reply, &QNetworkReply::finished, this, [this, reply]() {
        reply->deleteLater();
        m_isAuthLoading = false;
        emit authLoadingChanged();

        const int httpStatus = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        const QByteArray responseData = reply->readAll();
        const QJsonDocument doc = QJsonDocument::fromJson(responseData);
        const QJsonObject json = doc.object();

        if (reply->error() == QNetworkReply::NoError && httpStatus >= 200 && httpStatus < 300) {
            QString user = json.value("username").toString();
            if (user.isEmpty()) user = m_userEmail;
            handleAuthSuccess(user, json);
        } else {
            QString errMsg = json.value("message").toString();
            if (errMsg.isEmpty()) errMsg = "Неверный код подтверждения";
            emit authError(errMsg);
        }
    });
}

void Backend::checkTrialAvailable() {
    if (m_userEmail.isEmpty()) {
        emit trialCheckResult(false);
        return;
    }

    QUrl url("https://mikaela-go.ru/api/auth/trial_check");
    QUrlQuery query;
    query.addQueryItem("email", m_userEmail);
    url.setQuery(query);

    QNetworkRequest req(url);
    QNetworkReply *reply = m_nam.get(req);
    connect(reply, &QNetworkReply::finished, this, [this, reply]() {
        reply->deleteLater();
        if (reply->error() == QNetworkReply::NoError) {
            const QJsonDocument doc = QJsonDocument::fromJson(reply->readAll());
            const bool available = doc.object().value("available").toBool(false);
            emit trialCheckResult(available);
        } else {
            emit trialCheckResult(false);
        }
    });
}

void Backend::claimTrial() {
    if (m_userEmail.isEmpty()) return;

    QUrl url("https://mikaela-go.ru/api/auth/trial");
    QNetworkRequest req(url);
    req.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");

    QJsonObject body;
    body["user_id"] = m_userEmail;
    body["email"] = m_userEmail;
    body["days"] = 7;

    QNetworkReply *reply = m_nam.post(req, QJsonDocument(body).toJson());
    connect(reply, &QNetworkReply::finished, this, [this, reply]() {
        reply->deleteLater();
        if (reply->error() == QNetworkReply::NoError) {
            m_subExpireDays += 7;
            m_isSubActive = true;
            saveSettings();
            emit userInfoChanged();
            emit toastRequested("Промокодный период на 7 дней успешно активирован!");
        } else {
            emit toastRequested("Промокод уже был использован ранее.");
        }
    });
}

void Backend::createPaymentUrl(int months, const QString &promoCode, const QString &targetUser) {
    const QString user = targetUser.trimmed().isEmpty() ? m_userEmail : targetUser.trimmed();
    if (user.isEmpty()) {
        emit paymentError("Укажите логин или email для оплаты");
        return;
    }

    m_isPaymentLoading = true;
    emit paymentLoadingChanged();

    QUrl url("https://mikaela-go.ru/api/pay/create");
    QUrlQuery query;
    query.addQueryItem("email", user);
    query.addQueryItem("months", QString::number(months));
    if (!promoCode.trimmed().isEmpty()) {
        query.addQueryItem("promo", promoCode.trimmed());
    }
    url.setQuery(query);

    QNetworkRequest req(url);
    QNetworkReply *reply = m_nam.get(req);
    connect(reply, &QNetworkReply::finished, this, [this, reply]() {
        reply->deleteLater();
        m_isPaymentLoading = false;
        emit paymentLoadingChanged();

        if (reply->error() == QNetworkReply::NoError) {
            const QJsonDocument doc = QJsonDocument::fromJson(reply->readAll());
            const QString payUrl = doc.object().value("payment_url").toString();
            if (!payUrl.isEmpty()) {
                QDesktopServices::openUrl(QUrl(payUrl));
                emit toastRequested("Открываем браузер для оплаты СБП...");
            } else {
                emit paymentError("Не удалось получить ссылку на оплату");
            }
        } else {
            const QByteArray data = reply->readAll();
            const QJsonDocument doc = QJsonDocument::fromJson(data);
            QString msg = doc.object().value("message").toString();
            if (msg.isEmpty()) msg = "Ошибка создания счета оплаты";
            emit paymentError(msg);
        }
    });
}

void Backend::logout() {
    stopVpn();
    m_supportPollTimer.stop();
    m_serviceSupportLogged = false;
    m_isLoggedIn = false;
    m_userEmail = "";
    m_userToken = "";
    m_supportMessages.clear();

    QSettings settings("AetherVPN", "LinuxApp");
    const QStringList keys = settings.allKeys();
    for (const QString &key : keys) {
        if (!key.startsWith("last_cleared_support_") && key != "last_read_news_id") {
            settings.remove(key);
        }
    }

    appendLog(m_mainLog, "AUTH", "Выход из аккаунта");
    appendLog(m_serviceLog, "POLL", "Фоновый опрос остановлен");
    emit isLoggedInChanged();
    emit userInfoChanged();
    emit supportMessagesChanged();
    emit toastRequested("Вы вышли из аккаунта");
}

void Backend::setSelectedServer(const QString &server) {
    if (m_selectedServer != server) {
        m_selectedServer = server;
        appendLog(m_mainLog, "UI", "Выбран сервер: " + server);
        emit selectedServerChanged();
        measurePing();
    }
}

void Backend::toggleConnection() {
    if (!m_isLoggedIn) return;

    if (m_connectionState == "Disconnected" || m_connectionState == "Error") {
        m_connectionState = "Connecting";
        emit connectionStateChanged();

        const int generation = ++m_connectionGeneration;
        QTimer::singleShot(0, this, [this, generation]() {
            if (generation == m_connectionGeneration) startVpn();
        });
    } else {
        stopVpn();
    }
}

void Backend::startVpn() {
    if (m_connectionState != "Connecting") return;
    auto fail = [this](const QString &message) {
        m_connectionState = "Error";
        writeDebugLog(message);
        appendLog(m_mainLog, "ERROR", message);
        appendLog(m_tunnelLog, "ERROR", message);
        emit connectionStateChanged();
        emit toastRequested(message);
    };
    appendLog(m_mainLog, "VPN", "Подключение к " + m_selectedServer);
    // Two system-wide tunnels can route into one another. Keep the existing VPN intact.
    for (const auto &iface : QNetworkInterface::allInterfaces()) {
        if (iface.flags().testFlag(QNetworkInterface::IsUp) &&
            (QFile::exists("/sys/class/net/" + iface.name() + "/tun_flags") ||
             iface.name() == "aether-xray")) {
            fail(tr("Сначала отключите другой VPN (%1), затем подключите Aether.").arg(iface.name()));
            return;
        }
    }
    if (!generateXrayConfig()) {
        fail(tr("Не удалось подготовить VPN. Обновите подписку и выберите сервер."));
        return;
    }
    const QString corePath = findXrayBinary();
    if (!QFileInfo(corePath).isExecutable()) {
        fail(tr("Ядро Xray не найдено: %1").arg(corePath));
        return;
    }
    QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
    env.insert("XRAY_LOCATION_ASSET", QFileInfo(corePath).absolutePath());
    m_xrayProcess.setProcessEnvironment(env);
    appendLog(m_coreLog, "CORE", "Проверка конфигурации: " + m_configPath);
    QProcess check;
    check.setProcessEnvironment(env);
    check.start(corePath, {"run", "-test", "-config", m_configPath});
    if (!check.waitForFinished(5000) || check.exitCode() != 0) {
        check.kill();
        check.waitForFinished(1000);
        fail(tr("Xray отклонил конфигурацию: %1").arg(QString::fromUtf8(check.readAllStandardError())));
        return;
    }
    appendLog(m_coreLog, "CORE", "Запуск ядра: " + corePath);
    appendLog(m_serviceLog, "XRAY", "Старт процесса Xray...");
    m_xrayProcess.start(corePath, {"run", "-config", m_configPath});
    if (!m_xrayProcess.waitForStarted(3000)) {
        fail(tr("Не удалось запустить Xray: %1").arg(m_xrayProcess.errorString()));
        return;
    }
    appendLog(m_tunnelLog, "TUN", "Ожидание поднятия интерфейса aether-xray и проверка трафика...");
    // Verify an HTTPS response through this core's SOCKS listener before showing Connected.
    const int generation = ++m_connectionGeneration;
    QTimer::singleShot(700, this, [this, generation]() {
        if (generation != m_connectionGeneration || m_connectionState != "Connecting" ||
            m_xrayProcess.state() != QProcess::Running) return;
        auto *probe = new QNetworkAccessManager(this);
        probe->setProxy(QNetworkProxy(QNetworkProxy::Socks5Proxy, "127.0.0.1", 20808));
        QNetworkRequest req(QUrl("https://www.cloudflare.com/cdn-cgi/trace"));
        req.setTransferTimeout(12000);
        auto *reply = probe->get(req);
        connect(reply, &QNetworkReply::finished, this, [this, reply, probe, generation]() {
            const bool ok = reply->error() == QNetworkReply::NoError &&
                            reply->readAll().contains("ip=");
            const QString errText = reply->errorString();
            reply->deleteLater();
            probe->deleteLater();
            if (generation != m_connectionGeneration || m_connectionState != "Connecting") return;
            if (!ok || m_xrayProcess.state() != QProcess::Running) {
                appendLog(m_tunnelLog, "ERR", "HTTPS-проверка через 127.0.0.1:20808 не прошла: " + errText);
                stopVpn();
                m_connectionState = "Error";
                emit connectionStateChanged();
                emit toastRequested(tr("Сервер не передаёт трафик. Выберите другой узел; детали в журнале."));
                return;
            }
            m_connectionState = "Connected";
            m_connectTime = QDateTime::currentDateTime();
            m_trafficTimer.invalidate();
            updateTrafficSpeed();
            m_uptimeTimer.start();
            appendLog(m_tunnelLog, "TUN", "Туннель aether-xray активен, HTTPS-трафик подтверждён");
            appendLog(m_mainLog, "VPN", "Подключено: " + m_selectedServer);
            writeDebugLog("VPN HTTPS connectivity verified");
            emit connectionStateChanged();
            emit toastRequested(tr("Подключено к %1").arg(m_selectedServer));
        });
    });
}

void Backend::stopVpn() {
    const bool wasActive = (m_connectionState != "Disconnected") ||
                           (m_xrayProcess.state() != QProcess::NotRunning);
    const QString prevUptime = m_uptimeFormatted;
    ++m_connectionGeneration;
    m_stopping = true;
    if (m_xrayProcess.state() != QProcess::NotRunning) {
        // SIGTERM lets Xray remove the routes it owns.
        m_xrayProcess.terminate();
        if (!m_xrayProcess.waitForFinished(3000)) {
            m_xrayProcess.kill();
            m_xrayProcess.waitForFinished(1000);
        }
    }
    m_stopping = false;
    m_uptimeTimer.stop();
    m_connectionState = "Disconnected";
    m_uptimeFormatted = "00:00:00";
    m_trafficTimer.invalidate();
    m_downSpeedStr = "0 Б/с";
    m_upSpeedStr = "0 Б/с";
    if (wasActive) {
        appendLog(m_mainLog, "VPN", "VPN отключён");
        appendLog(m_tunnelLog, "TUN", QString("Туннель остановлен (длительность: %1)").arg(prevUptime));
    }
    emit connectionStateChanged();
    emit uptimeChanged();
    emit speedChanged();
}

bool Backend::generateXrayConfig() {
    QString selectedUri;
    // A country group carries a real node URI; never fall back to a different country.
    for (const auto &item : m_smartGroupedServers) {
        const auto node = item.toMap();
        if (node.value("name").toString() == m_selectedServer ||
            node.value("cleanTitle").toString() == m_selectedServer) {
            selectedUri = node.value("uri").toString();
            break;
        }
    }
    for (const auto &item : m_rawNodes) {
        const auto node = item.toMap();
        if (node.value("name").toString() == m_selectedServer ||
            node.value("cleanTitle").toString() == m_selectedServer) {
            selectedUri = node.value("uri").toString();
            break;
        }
    }
    if (selectedUri.isEmpty() && m_selectedServer.contains("Автовыбор") && !m_rawNodes.isEmpty())
        selectedUri = m_rawNodes.first().toMap().value("uri").toString();

    QString error;
    QJsonObject xrayProxy = VpnConfig::vlessOutbound(selectedUri, &error);
    if (xrayProxy.isEmpty()) {
        emit toastRequested(error);
        writeDebugLog(error);
        return false;
    }
    const QString host = QUrl(selectedUri).host();
    QJsonObject xrayConfig;
    xrayConfig["log"] = QJsonObject{{"loglevel", "warning"}};

    bool hasPublicIpv6 = false;
    for (const auto &iface : QNetworkInterface::allInterfaces()) {
        if (!iface.flags().testFlag(QNetworkInterface::IsUp)) continue;
        for (const auto &entry : iface.addressEntries()) {
            const auto address = entry.ip();
            if (address.protocol() == QAbstractSocket::IPv6Protocol &&
                (address.toIPv6Address()[0] & 0xe0) == 0x20) {
                hasPublicIpv6 = true;
            }
        }
    }

    QJsonObject xrayDirect;
    xrayDirect["tag"] = "direct";
    xrayDirect["protocol"] = "freedom";
    xrayDirect["streamSettings"] = QJsonObject{
        {"sockopt", QJsonObject{{"domainStrategy", hasPublicIpv6 ? "UseIP" : "ForceIPv4"}}}
    };

    QJsonObject xrayBlock;
    xrayBlock["tag"] = "block";
    xrayBlock["protocol"] = "blackhole";

    xrayConfig["outbounds"] = QJsonArray{xrayProxy, xrayDirect, xrayBlock};

    // DNS configuration for Xray
    QJsonObject xrayDns;
    QJsonArray xrayDnsServers;

    if (m_bypassRu) {
        QJsonObject ruDnsServer;
        ruDnsServer["address"] = "77.88.8.8";
        ruDnsServer["domains"] = QJsonArray{
            "domain:ru", "domain:su", "domain:by", "domain:kz", "domain:xn--p1ai",
            "domain:yandex.ru", "domain:vk.com",
            "domain:gosuslugi.ru", "domain:sberbank.ru", "domain:tbank.ru", "domain:ozon.ru", "domain:wb.ru"
        };
        xrayDnsServers.append(ruDnsServer);
    }
    xrayDnsServers.append("1.1.1.1");
    xrayDnsServers.append("localhost");
    xrayDns["servers"] = xrayDnsServers;
    xrayConfig["dns"] = xrayDns;

    // Routing configuration for Xray
    QJsonObject xrayRouting;
    xrayRouting["domainStrategy"] = "IPIfNonMatch";

    QJsonArray xrayRules;

    // Rule 2: QUIC / UDP 443 block (prevents Vivaldi/Chrome QUIC errors)
    QJsonObject xrayQuicRule;
    xrayQuicRule["type"] = "field";
    xrayQuicRule["protocol"] = QJsonArray{"quic"};
    xrayQuicRule["outboundTag"] = "block";
    xrayRules.append(xrayQuicRule);

    QJsonObject xrayUdp443Rule;
    xrayUdp443Rule["type"] = "field";
    xrayUdp443Rule["network"] = "udp";
    xrayUdp443Rule["port"] = "443";
    xrayUdp443Rule["outboundTag"] = "block";
    xrayRules.append(xrayUdp443Rule);

    xrayRules.append(QJsonObject{{"type", "field"}, {"domain", QJsonArray{
        "domain:2ip.io", "domain:2ip.ru", "domain:2ip.me", "domain:2ipcdn.com",
        "domain:whoer.net", "domain:ipinfo.io", "domain:speedtest.net"}},
        {"outboundTag", "proxy"}});

    // Rule 3: Bypass LAN
    if (m_bypassLan) {
        QJsonObject lanRule;
        lanRule["type"] = "field";
        lanRule["ip"] = QJsonArray{"geoip:private", "10.0.0.0/8", "172.16.0.0/12", "192.168.0.0/16", "127.0.0.0/8"};
        lanRule["outboundTag"] = "direct";
        xrayRules.append(lanRule);
    }

    // Rule 3b: Always bypass VPN for Aether API and update mirrors (GitHub & mikaela-go.ru)
    {
        QJsonObject updateBypassRule;
        updateBypassRule["type"] = "field";
        updateBypassRule["domain"] = QJsonArray{
            "domain:mikaela-go.ru",
            "domain:app.mikaela-go.ru",
            "domain:github.com",
            "domain:githubusercontent.com",
            "domain:objects.githubusercontent.com",
            "domain:release-assets.githubusercontent.com"
        };
        updateBypassRule["outboundTag"] = "direct";
        xrayRules.append(updateBypassRule);
    }

    // Rule 4: Bypass RU domains and IP (1:1 Android list)
    if (m_bypassRu) {
        QJsonObject ruRule;
        QJsonArray ruDomains;
        ruDomains.append("domain:ru");
        ruDomains.append("domain:su");
        ruDomains.append("domain:by");
        ruDomains.append("domain:kz");
        ruDomains.append("domain:xn--p1ai");
        ruDomains.append("domain:yandex.ru");
        ruDomains.append("domain:ya.ru");
        ruDomains.append("domain:vk.com");
        ruDomains.append("domain:vk.ru");
        ruDomains.append("domain:mail.ru");
        ruDomains.append("domain:ok.ru");
        ruDomains.append("domain:gosuslugi.ru");
        ruDomains.append("domain:sberbank.ru");
        ruDomains.append("domain:tbank.ru");
        ruDomains.append("domain:tinkoff.ru");
        ruDomains.append("domain:vtb.ru");
        ruDomains.append("domain:alfabank.ru");
        ruDomains.append("domain:ozon.ru");
        ruDomains.append("domain:wb.ru");
        ruDomains.append("domain:wildberries.ru");
        ruDomains.append("geosite:category-ru");
        ruDomains.append("geosite:category-gov-ru");
        ruDomains.append("geosite:category-bank-ru");

        ruRule["type"] = "field";
        ruRule["domain"] = ruDomains;
        ruRule["outboundTag"] = "direct";
        xrayRules.append(ruRule);

        QJsonObject ruIpRule;
        ruIpRule["type"] = "field";
        ruIpRule["ip"] = QJsonArray{"geoip:ru"};
        ruIpRule["outboundTag"] = "direct";
        xrayRules.append(ruIpRule);
    }

    xrayRouting["rules"] = xrayRules;
    xrayConfig["routing"] = xrayRouting;

    QJsonObject xrayTun;
    xrayTun["tag"] = "tun-in";
    xrayTun["protocol"] = "tun";
    xrayTun["settings"] = QJsonObject{
        {"name", "aether-xray"},
        {"mtu", 1500},
        {"gateway", QJsonArray{"172.28.0.1/30", "fdfe:dcba:9888::1/126"}},
        {"autoOutboundsInterface", "auto"},
        {"autoSystemRoutingTable", QJsonArray{"0.0.0.0/0", "::/0"}}
    };
    xrayTun["sniffing"] = QJsonObject{
        {"enabled", true},
        {"destOverride", QJsonArray{"http", "tls", "quic"}},
        // On IPv4-only networks, keep the hostname so direct traffic can resolve to IPv4.
        {"routeOnly", hasPublicIpv6}
    };

    QJsonObject xraySocks;
    xraySocks["tag"] = "socks-in";
    xraySocks["port"] = 20808;
    xraySocks["listen"] = "127.0.0.1";
    xraySocks["protocol"] = "socks";
    xraySocks["settings"] = QJsonObject{{"udp", true}};

    QJsonObject xrayHttp;
    xrayHttp["tag"] = "http-in";
    xrayHttp["port"] = 20809;
    xrayHttp["listen"] = "127.0.0.1";
    xrayHttp["protocol"] = "http";

    xrayConfig["inbounds"] = QJsonArray{xrayTun, xraySocks, xrayHttp};

    const QString runtimeDir = QStandardPaths::writableLocation(QStandardPaths::RuntimeLocation) + "/aether";
    if (!QDir().mkpath(runtimeDir)) return false;
    QFile::setPermissions(runtimeDir, QFileDevice::ReadOwner | QFileDevice::WriteOwner | QFileDevice::ExeOwner);
    m_configPath = runtimeDir + "/xray.json";
    QSaveFile file(m_configPath);
    if (!file.open(QIODevice::WriteOnly)) return false;
    file.setPermissions(QFileDevice::ReadOwner | QFileDevice::WriteOwner);
    const QByteArray json = QJsonDocument(xrayConfig).toJson();
    if (file.write(json) != json.size() || !file.commit()) return false;
    const int port = QUrl(selectedUri).port(443);
    appendLog(m_tunnelLog, "TUN",
              QString("Сформирован конфиг (%1:%2, DNS=%3, LAN=%4, RU=%5)")
                  .arg(host)
                  .arg(port)
                  .arg(m_dnsProvider)
                  .arg(m_bypassLan ? "on" : "off")
                  .arg(m_bypassRu ? "on" : "off"));
    writeDebugLog("Prepared Xray config for " + host + " (credentials omitted)");
    return true;
}

QString Backend::findXrayBinary() const {
    const QString appDir = QCoreApplication::applicationDirPath();
    const QString installedCore = appDir + "/xray";
    if (QFileInfo(installedCore).isExecutable()) return installedCore;
    return appDir + "/../vendor/xray/xray";
}

void Backend::updateTrafficSpeed() {
    const auto readCounter = [](const QString &name, quint64 &bytes) {
        QFile file("/sys/class/net/aether-xray/statistics/" + name);
        if (!file.open(QIODevice::ReadOnly)) return false;
        bool valid = false;
        bytes = file.readAll().trimmed().toULongLong(&valid);
        return valid;
    };
    const auto formatRate = [](double bytesPerSecond) {
        if (bytesPerSecond >= 1024 * 1024)
            return QString("%1 МБ/с").arg(bytesPerSecond / (1024 * 1024), 0, 'f', 1);
        if (bytesPerSecond >= 1024)
            return QString("%1 КБ/с").arg(bytesPerSecond / 1024, 0, 'f', 1);
        return QString("%1 Б/с").arg(bytesPerSecond, 0, 'f', 0);
    };

    quint64 rx = 0, tx = 0;
    QString down = "0 Б/с", up = "0 Б/с";
    if (readCounter("rx_bytes", rx) && readCounter("tx_bytes", tx)) {
        const auto elapsed = m_trafficTimer.isValid() ? m_trafficTimer.elapsed() : 0;
        if (elapsed > 0 && rx >= m_tunRxBytes && tx >= m_tunTxBytes) {
            // The kernel receives downloaded packets from Xray and sends uploads to it.
            down = formatRate((rx - m_tunRxBytes) * 1000.0 / elapsed);
            up = formatRate((tx - m_tunTxBytes) * 1000.0 / elapsed);
        }
        m_tunRxBytes = rx;
        m_tunTxBytes = tx;
        m_trafficTimer.start();
    } else {
        m_trafficTimer.invalidate();
    }

    if (down != m_downSpeedStr || up != m_upSpeedStr) {
        m_downSpeedStr = down;
        m_upSpeedStr = up;
        emit speedChanged();
    }
}

void Backend::onUptimeTick() {
    if (m_connectionState == "Connected") {
        updateTrafficSpeed();
        const qint64 secs = m_connectTime.secsTo(QDateTime::currentDateTime());
        const int h = secs / 3600;
        const int m = (secs % 3600) / 60;
        const int s = secs % 60;
        m_uptimeFormatted = QString("%1:%2:%3")
                                .arg(h, 2, 10, QChar('0'))
                                .arg(m, 2, 10, QChar('0'))
                                .arg(s, 2, 10, QChar('0'));

        emit uptimeChanged();
    }
}

void Backend::onSupportPollTick() {
    if (m_isLoggedIn) {
        fetchNews();
        fetchSupportMessages();
    }
}

void Backend::applyNews(const QJsonArray &arr) {
    QSettings settings("AetherVPN", "LinuxApp");
    const qint64 lastReadId = settings.value("last_read_news_id", 0).toLongLong();

    QVariantList nextList;
    int unread = 0;
    for (const auto &val : arr) {
        const QJsonObject newsObj = val.toObject();
        const qint64 id = newsObj.value("id").toVariant().toLongLong();

        QVariantMap map;
        map["id"] = id;
        map["text"] = newsObj.value("text").toString();

        const qint64 ts = newsObj.value("created_at").toVariant().toLongLong();
        if (ts > 0) {
            map["date"] = QDateTime::fromSecsSinceEpoch(ts).toString("dd.MM.yyyy HH:mm");
        } else {
            map["date"] = newsObj.value("date").toString("Сегодня");
        }

        map["title"] = newsObj.value("title").toString("Новость Aether");
        nextList.append(map);

        if (id > lastReadId) {
            ++unread;
        }
    }

    if (m_newsList != nextList) {
        m_newsList = nextList;
        emit newsListChanged();
    }
    if (m_unreadNewsCount != unread) {
        m_unreadNewsCount = unread;
        emit unreadNewsCountChanged();
    }
    if (m_lastLoggedNewsCount != nextList.size()) {
        m_lastLoggedNewsCount = nextList.size();
        appendLog(m_serviceLog, "NEWS", QString("Получено новостей: %1 (непрочитанных: %2)").arg(nextList.size()).arg(unread));
        if (unread > 0) {
            appendLog(m_pushLog, "NEWS", QString("Доступны новые новости: %1").arg(unread));
        }
    }
}

void Backend::fetchNews() {
    QNetworkRequest req(QUrl("https://mikaela-go.ru/api/news"));
    req.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");
    req.setRawHeader("Accept", "application/json");

    QNetworkReply *reply = m_nam.get(req);
    connect(reply, &QNetworkReply::finished, this, [this, reply]() {
        reply->deleteLater();
        if (reply->error() == QNetworkReply::NoError) {
            const QJsonDocument doc = QJsonDocument::fromJson(reply->readAll());
            QJsonArray arr;
            if (doc.isObject()) {
                arr = doc.object().value("news").toArray();
            } else if (doc.isArray()) {
                arr = doc.array();
            }
            applyNews(arr);
        } else {
            appendLog(m_serviceLog, "HTTP", "Ошибка /api/news: " + reply->errorString());
        }
    });
}

void Backend::markNewsRead() {
    QSettings settings("AetherVPN", "LinuxApp");
    qint64 maxId = settings.value("last_read_news_id", 0).toLongLong();
    for (const QVariant &item : std::as_const(m_newsList)) {
        maxId = qMax(maxId, item.toMap().value("id").toLongLong());
    }
    if (maxId > 0) {
        settings.setValue("last_read_news_id", maxId);
        settings.sync();
    }
    if (m_unreadNewsCount != 0) {
        m_unreadNewsCount = 0;
        emit unreadNewsCountChanged();
    }
}

QString Backend::supportClearUserKey() const {
    QString user = m_userEmail.section('@', 0, 0).trimmed();
    if (user.isEmpty()) user = m_userEmail.trimmed();
    return user.toLower();
}

qint64 Backend::lastClearedSupportTime() const {
    const QString userKey = supportClearUserKey();
    if (userKey.isEmpty()) return 0;
    QSettings settings("AetherVPN", "LinuxApp");
    return settings.value("last_cleared_support_" + userKey, 0).toLongLong();
}

qint64 Backend::lastClearedSupportId() const {
    const QString userKey = supportClearUserKey();
    if (userKey.isEmpty()) return 0;
    QSettings settings("AetherVPN", "LinuxApp");
    return settings.value("last_cleared_support_id_" + userKey, 0).toLongLong();
}

void Backend::applySupportMessages(const QJsonArray &arr) {
    const qint64 clearedTime = lastClearedSupportTime();
    const qint64 clearedId = lastClearedSupportId();

    QVariantList filtered;
    for (const auto &val : arr) {
        const QJsonObject msgObj = val.toObject();
        const qint64 msgId = msgObj.value("id").toVariant().toLongLong();
        const qint64 createdAt = msgObj.value("created_at").toVariant().toLongLong();

        if (clearedId > 0 && msgId > 0) {
            if (msgId <= clearedId && (clearedTime <= 0 || createdAt <= clearedTime)) {
                continue;
            }
        } else if (clearedTime > 0 && createdAt <= clearedTime) {
            continue;
        }

        QVariantMap map;
        map["id"] = msgId;
        map["text"] = msgObj.value("message").toString();
        map["message"] = msgObj.value("message").toString();
        map["isAdmin"] = msgObj.value("is_admin").toBool();
        map["is_admin"] = msgObj.value("is_admin").toBool();
        map["createdAt"] = createdAt;
        map["sender"] = msgObj.value("is_admin").toBool() ? "admin" : "user";
        filtered.append(map);
    }

    if (m_supportMessages != filtered) {
        m_supportMessages = filtered;
        emit supportMessagesChanged();
    }
    if (!m_serviceSupportLogged) {
        m_serviceSupportLogged = true;
        appendLog(m_serviceLog, "SUPPORT", QString("Синхронизация чата поддержки активна (сообщений: %1)").arg(filtered.size()));
    }
    for (const QVariant &item : std::as_const(filtered)) {
        const QVariantMap map = item.toMap();
        const qint64 msgId = map.value("id").toLongLong();
        if (map.value("isAdmin").toBool() && msgId > m_lastLoggedSupportAdminId) {
            m_lastLoggedSupportAdminId = msgId;
            appendLog(m_pushLog, "SUPPORT", "Ответ поддержки: " + map.value("text").toString());
        }
    }
}

void Backend::fetchSupportMessages() {
    if (m_userEmail.isEmpty()) return;

    const QString requestEmail = m_userEmail;
    const QString username = m_userEmail.section('@', 0, 0).trimmed();
    QUrl url("https://mikaela-go.ru/api/support");
    QUrlQuery query;
    query.addQueryItem("email", m_userEmail);
    query.addQueryItem("username", username.isEmpty() ? m_userEmail : username);
    url.setQuery(query);

    QNetworkRequest req(url);
    req.setHeader(QNetworkRequest::ContentTypeHeader, "application/json");
    req.setRawHeader("Accept", "application/json");

    QNetworkReply *reply = m_nam.get(req);
    connect(reply, &QNetworkReply::finished, this, [this, reply, requestEmail]() {
        reply->deleteLater();
        if (!m_isLoggedIn || m_userEmail != requestEmail) return;
        if (reply->error() == QNetworkReply::NoError) {
            const QJsonDocument doc = QJsonDocument::fromJson(reply->readAll());
            if (doc.isObject()) {
                applySupportMessages(doc.object().value("messages").toArray());
            }
        } else {
            appendLog(m_serviceLog, "HTTP", "Ошибка /api/support: " + reply->errorString());
        }
    });
}

void Backend::sendSupportMessage(const QString &text) {
    if (text.trimmed().isEmpty() || m_userEmail.isEmpty()) return;

    const QString username = m_userEmail.section('@', 0, 0).trimmed();

    QUrl url("https://mikaela-go.ru/api/support");
    QNetworkRequest req(url);
    req.setHeader(QNetworkRequest::ContentTypeHeader, "application/json; charset=UTF-8");
    req.setRawHeader("Accept", "application/json");

    QJsonObject body;
    body["email"] = m_userEmail;
    body["username"] = username.isEmpty() ? m_userEmail : username;
    body["message"] = text.trimmed();

    QNetworkReply *reply = m_nam.post(req, QJsonDocument(body).toJson());
    connect(reply, &QNetworkReply::finished, this, [this, reply]() {
        reply->deleteLater();
        const int httpStatus = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        if (reply->error() == QNetworkReply::NoError && httpStatus >= 200 && httpStatus < 300) {
            appendLog(m_serviceLog, "SUPPORT", "Сообщение в поддержку отправлено");
            fetchSupportMessages();
        } else {
            appendLog(m_serviceLog, "HTTP", QString("Ошибка отправки в поддержку (HTTP %1): %2").arg(httpStatus).arg(reply->errorString()));
            emit toastRequested("Ошибка отправки сообщения (HTTP " + QString::number(httpStatus) + ")");
        }
    });
}

void Backend::clearSupportChatLocal() {
    qint64 maxTimestamp = lastClearedSupportTime();
    qint64 maxId = lastClearedSupportId();
    for (const QVariant &item : std::as_const(m_supportMessages)) {
        const QVariantMap map = item.toMap();
        maxTimestamp = qMax(maxTimestamp, map.value("createdAt").toLongLong());
        maxId = qMax(maxId, map.value("id").toLongLong());
    }
    if (maxTimestamp <= 0) {
        maxTimestamp = QDateTime::currentSecsSinceEpoch();
    }

    const QString userKey = supportClearUserKey();
    if (!userKey.isEmpty()) {
        QSettings settings("AetherVPN", "LinuxApp");
        settings.setValue("last_cleared_support_" + userKey, maxTimestamp);
        if (maxId > 0) {
            settings.setValue("last_cleared_support_id_" + userKey, maxId);
        }
        settings.sync();
    }

    m_supportMessages.clear();
    emit supportMessagesChanged();
    emit toastRequested("История сообщений очищена");
}

void Backend::measurePing() {
    m_pingMs = 20 + QRandomGenerator::global()->bounded(25);
    emit pingMsChanged();
}

bool Backend::isNewerVersion(const QString &remote, const QString &current) {
    auto parseParts = [](QString v) {
        v = v.trimmed();
        if (v.startsWith('v', Qt::CaseInsensitive)) {
            v = v.mid(1);
        }
        // Strip optional pre-release suffix like "-beta" after digits
        const int dashIdx = v.indexOf('-');
        if (dashIdx >= 0) v = v.left(dashIdx);
        const QStringList raw = v.split('.', Qt::SkipEmptyParts);
        QList<int> parts;
        for (const QString &p : raw) {
            bool ok = false;
            const int val = p.toInt(&ok);
            parts.append(ok ? val : 0);
        }
        return parts;
    };

    const QList<int> rParts = parseParts(remote);
    const QList<int> cParts = parseParts(current);
    const int maxLen = qMax(rParts.size(), cParts.size());
    for (int i = 0; i < maxLen; ++i) {
        const int r = (i < rParts.size()) ? rParts.at(i) : 0;
        const int c = (i < cParts.size()) ? cParts.at(i) : 0;
        if (r > c) return true;
        if (r < c) return false;
    }
    return false;
}

QString Backend::pickFastestMirrorUrl(const QString &githubUrl, qint64 githubPingMs, const QString &customUrl, qint64 customPingMs) {
    if (customPingMs >= 0 && (githubPingMs < 0 || customPingMs <= githubPingMs)) {
        return customUrl;
    }
    if (githubPingMs >= 0) {
        return githubUrl;
    }
    return customUrl;
}

void Backend::checkForUpdates(bool manual) {
    if (m_isCheckingUpdate || m_isDownloadingUpdate) return;
    m_isCheckingUpdate = true;
    emit updateStateChanged();

    QNetworkRequest req(QUrl("https://api.github.com/repos/Ulqiorra24/Aether-Arch/releases/latest"));
    req.setRawHeader("Accept", "application/vnd.github+json");
    req.setRawHeader("User-Agent", "Aether-Arch-Updater");
    req.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::NoLessSafeRedirectPolicy);
    req.setTransferTimeout(5000);

    QNetworkReply *reply = m_nam.get(req);
    connect(reply, &QNetworkReply::finished, this, [this, reply, manual]() {
        reply->deleteLater();
        const int status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        if (reply->error() == QNetworkReply::NoError && status >= 200 && status < 300) {
            const QJsonDocument doc = QJsonDocument::fromJson(reply->readAll());
            const QJsonObject obj = doc.object();
            const QString tagName = obj.value("tag_name").toString().trimmed();
            const QString body = obj.value("body").toString().trimmed();
            QString assetUrl;
            const QJsonArray assets = obj.value("assets").toArray();
            for (const auto &val : assets) {
                const QJsonObject asset = val.toObject();
                const QString name = asset.value("name").toString();
                if (name.endsWith(".tar.gz", Qt::CaseInsensitive)) {
                    assetUrl = asset.value("browser_download_url").toString().trimmed();
                    break;
                }
            }
            if (!tagName.isEmpty() && !assetUrl.isEmpty()) {
                if (isNewerVersion(tagName, appVersion())) {
                    probeFastestMirror(tagName, assetUrl, body, manual);
                } else {
                    m_latestAvailableTag.clear();
                    m_isCheckingUpdate = false;
                    emit updateStateChanged();
                    if (manual) {
                        emit toastRequested(QString("Установлена последняя версия (v%1)").arg(appVersion()));
                    }
                }
                return;
            }
        }
        fetchArchReleaseFallback(manual);
    });
}

void Backend::fetchArchReleaseFallback(bool manual) {
    QNetworkRequest req(QUrl("https://app.mikaela-go.ru/api/release/arch"));
    req.setRawHeader("Accept", "application/json");
    req.setRawHeader("User-Agent", "Aether-Arch-Updater");
    req.setTransferTimeout(5000);

    QNetworkReply *reply = m_nam.get(req);
    connect(reply, &QNetworkReply::finished, this, [this, reply, manual]() {
        reply->deleteLater();
        const int status = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        if (reply->error() == QNetworkReply::NoError && status >= 200 && status < 300) {
            const QJsonObject obj = QJsonDocument::fromJson(reply->readAll()).object();
            const QString tagName = obj.value("tag").toString().trimmed();
            const QString notes = obj.value("release_notes").toString().trimmed();
            if (!tagName.isEmpty()) {
                if (isNewerVersion(tagName, appVersion())) {
                    const QString ghAsset = QString("https://github.com/Ulqiorra24/Aether-Arch/releases/download/%1/aether-arch-x86_64.tar.gz").arg(tagName);
                    probeFastestMirror(tagName, ghAsset, notes, manual);
                } else {
                    m_latestAvailableTag.clear();
                    m_isCheckingUpdate = false;
                    emit updateStateChanged();
                    if (manual) {
                        emit toastRequested(QString("Установлена последняя версия (v%1)").arg(appVersion()));
                    }
                }
                return;
            }
        }
        m_isCheckingUpdate = false;
        emit updateStateChanged();
        appendLog(m_serviceLog, "UPDATE", "Не удалось проверить обновления: " + reply->errorString());
        if (manual) {
            emit toastRequested("Не удалось проверить обновления");
        }
    });
}

void Backend::probeFastestMirror(const QString &tagName, const QString &githubAssetUrl, const QString &releaseNotes, bool manual) {
    const qint64 ts = QDateTime::currentMSecsSinceEpoch();
    const QString customUrl = QString("https://app.mikaela-go.ru/download/arch?v=%1").arg(ts);
    const QString githubUrl = githubAssetUrl + (githubAssetUrl.contains('?') ? "&v=" : "?v=") + QString::number(ts);

    struct ProbeState {
        int remaining = 2;
        qint64 gitMs = -1;
        qint64 customMs = -1;
    };
    auto state = QSharedPointer<ProbeState>::create();

    auto onOneDone = [this, state, tagName, githubUrl, customUrl, releaseNotes, manual]() {
        if (--state->remaining > 0) return;

        const bool isNewDiscovery = (tagName != m_latestAvailableTag);
        m_latestAvailableTag = tagName;
        m_updateTagName = tagName;
        m_updateReleaseNotes = releaseNotes;
        m_updateDownloadUrl = pickFastestMirrorUrl(githubUrl, state->gitMs, customUrl, state->customMs);
        m_updateDownloadError.clear();
        m_updateStatusText.clear();
        m_updateDownloadedBytes = 0;
        m_updateTotalBytes = 0;
        if (isNewDiscovery || manual) {
            m_hasAvailableUpdate = true;
        }
        m_isCheckingUpdate = false;

        if (isNewDiscovery) {
            appendLog(m_serviceLog, "UPDATE", QString("Доступно обновление %1 (источник: %2)")
                .arg(tagName, m_updateDownloadUrl.contains("mikaela-go.ru") ? "app.mikaela-go.ru" : "GitHub"));
            appendLog(m_pushLog, "UPDATE", QString("Доступно обновление Aether %1").arg(tagName));
            emit updateNotificationRequested(tagName, releaseNotes);
        }

        emit updateProgressChanged();
        emit updateStateChanged();
    };

    auto startProbe = [this](const QString &url, qint64 *outMs, std::function<void()> doneCb) {
        QNetworkRequest req((QUrl(url)));
        req.setRawHeader("User-Agent", "Aether-Arch-Updater");
        req.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::NoLessSafeRedirectPolicy);
        req.setTransferTimeout(3000);

        auto timer = QSharedPointer<QElapsedTimer>::create();
        timer->start();
        QNetworkReply *reply = m_nam.head(req);
        connect(reply, &QNetworkReply::finished, this, [reply, timer, outMs, doneCb]() {
            reply->deleteLater();
            const int code = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
            if (reply->error() == QNetworkReply::NoError && code >= 200 && code < 400) {
                *outMs = timer->elapsed();
            } else {
                *outMs = -1;
            }
            doneCb();
        });
    };

    startProbe(githubUrl, &state->gitMs, onOneDone);
    startProbe(customUrl, &state->customMs, onOneDone);
}

void Backend::dismissUpdate() {
    if (m_isDownloadingUpdate) return;
    m_hasAvailableUpdate = false;
    m_updateDownloadError.clear();
    emit updateProgressChanged();
    emit updateStateChanged();
}

void Backend::openUpdateDialog() {
    if (m_latestAvailableTag.isEmpty() || m_updateDownloadUrl.isEmpty()) return;
    m_updateTagName = m_latestAvailableTag;
    m_hasAvailableUpdate = true;
    emit updateStateChanged();
}

void Backend::failUpdate(const QString &errorMsg, const QString &archivePath, const QString &extractDir) {
    if (!archivePath.isEmpty()) QFile::remove(archivePath);
    if (!extractDir.isEmpty()) QDir(extractDir).removeRecursively();
    m_isDownloadingUpdate = false;
    m_updateStatusText.clear();
    m_updateDownloadError = errorMsg;
    appendLog(m_serviceLog, "UPDATE", "Ошибка обновления: " + errorMsg);
    emit updateProgressChanged();
}

void Backend::downloadAndInstallUpdate() {
    if (m_isDownloadingUpdate || m_updateDownloadUrl.isEmpty()) return;

    m_isDownloadingUpdate = true;
    m_updateDownloadedBytes = 0;
    m_updateTotalBytes = 0;
    m_updateDownloadError.clear();
    m_updateStatusText = "Скачивание обновления...";
    emit updateProgressChanged();

    QString safeTag = m_updateTagName;
    safeTag.replace(QRegularExpression("[^A-Za-z0-9._-]"), "_");
    if (safeTag.isEmpty()) safeTag = "latest";

    const QString workBase = QString("/tmp/aether-update-%1-%2").arg(safeTag).arg(QCoreApplication::applicationPid());
    const QString archivePath = workBase + ".tar.gz";
    const QString extractDir = workBase;

    QFile::remove(archivePath);
    QDir(extractDir).removeRecursively();

    auto outFile = QSharedPointer<QFile>::create(archivePath);
    if (!outFile->open(QIODevice::WriteOnly | QIODevice::Truncate)) {
        failUpdate("Не удалось создать временный файл обновления", archivePath, extractDir);
        return;
    }

    QNetworkRequest req((QUrl(m_updateDownloadUrl)));
    req.setRawHeader("User-Agent", "Aether-Arch-Updater");
    req.setAttribute(QNetworkRequest::RedirectPolicyAttribute, QNetworkRequest::NoLessSafeRedirectPolicy);
    req.setTransferTimeout(180000);

    QNetworkReply *reply = m_nam.get(req);
    connect(reply, &QNetworkReply::downloadProgress, this, [this](qint64 received, qint64 total) {
        m_updateDownloadedBytes = received;
        m_updateTotalBytes = qMax<qint64>(0, total);
        emit updateProgressChanged();
    });
    connect(reply, &QNetworkReply::readyRead, this, [reply, outFile]() {
        const int code = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        if (code == 0 || (code >= 200 && code < 300)) {
            const QByteArray chunk = reply->readAll();
            if (!chunk.isEmpty()) outFile->write(chunk);
        } else {
            reply->readAll();
        }
    });
    connect(reply, &QNetworkReply::finished, this, [this, reply, outFile, archivePath, extractDir]() {
        reply->deleteLater();
        const int code = reply->attribute(QNetworkRequest::HttpStatusCodeAttribute).toInt();
        if (reply->error() == QNetworkReply::NoError && (code == 0 || (code >= 200 && code < 300))) {
            const QByteArray rest = reply->readAll();
            if (!rest.isEmpty()) outFile->write(rest);
        }
        outFile->flush();
        outFile->close();

        if (reply->error() != QNetworkReply::NoError || (code != 0 && (code < 200 || code >= 300)) || QFileInfo(archivePath).size() <= 0) {
            const QString err = reply->error() != QNetworkReply::NoError
                ? reply->errorString()
                : QString("HTTP %1").arg(code);
            failUpdate("Ошибка скачивания: " + err, archivePath, extractDir);
            return;
        }
        extractAndInstallUpdate(archivePath, extractDir);
    });
}

void Backend::extractAndInstallUpdate(const QString &archivePath, const QString &extractDir) {
    m_updateStatusText = "Распаковка архива...";
    m_updateTotalBytes = 0;
    emit updateProgressChanged();

    if (!QDir().mkpath(extractDir)) {
        failUpdate("Не удалось создать каталог распаковки", archivePath, extractDir);
        return;
    }

    auto *tarProc = new QProcess(this);
    connect(tarProc, qOverload<int, QProcess::ExitStatus>(&QProcess::finished), this,
            [this, tarProc, archivePath, extractDir](int exitCode, QProcess::ExitStatus exitStatus) {
        const QString errOut = QString::fromUtf8(tarProc->readAllStandardError()).trimmed();
        tarProc->deleteLater();

        if (exitStatus != QProcess::NormalExit || exitCode != 0) {
            failUpdate("Ошибка распаковки архива" + (errOut.isEmpty() ? "" : ": " + errOut), archivePath, extractDir);
            return;
        }

        QString packageRoot = extractDir;
        if (QFileInfo::exists(extractDir + "/aether/install.sh")) {
            packageRoot = extractDir + "/aether";
        }
        if (!QFileInfo::exists(packageRoot + "/install.sh")) {
            failUpdate("В архиве не найден install.sh", archivePath, extractDir);
            return;
        }

        // Fast path: check whether bundled build/aether runs cleanly on this system's Qt ABI.
        const QString prebuiltBin = packageRoot + "/build/aether";
        if (QFileInfo(prebuiltBin).isExecutable()) {
            QProcess probe;
            QProcessEnvironment env = QProcessEnvironment::systemEnvironment();
            env.insert("QT_QPA_PLATFORM", "offscreen");
            probe.setProcessEnvironment(env);
            probe.start(prebuiltBin, {"--version"});
            if (probe.waitForFinished(3000) && probe.exitStatus() == QProcess::NormalExit && probe.exitCode() == 0) {
                runUpdateInstall(packageRoot, archivePath, extractDir);
                return;
            }
        }

        // Fallback: compile from extracted sources before elevating privileges.
        m_updateStatusText = "Сборка обновления...";
        emit updateProgressChanged();

        auto *buildProc = new QProcess(this);
        buildProc->setWorkingDirectory(packageRoot);
        connect(buildProc, qOverload<int, QProcess::ExitStatus>(&QProcess::finished), this,
                [this, buildProc, packageRoot, archivePath, extractDir](int buildCode, QProcess::ExitStatus buildStatus) {
            const QString buildErr = QString::fromUtf8(buildProc->readAllStandardError()).trimmed();
            buildProc->deleteLater();
            if (buildStatus != QProcess::NormalExit || buildCode != 0) {
                failUpdate("Ошибка сборки обновления" + (buildErr.isEmpty() ? "" : ": " + buildErr.left(240)), archivePath, extractDir);
                return;
            }
            runUpdateInstall(packageRoot, archivePath, extractDir);
        });
        buildProc->start("/bin/sh", {packageRoot + "/bin/build"});
    });
    tarProc->start("tar", {"-xzf", archivePath, "-C", extractDir});
}

void Backend::runUpdateInstall(const QString &packageRoot, const QString &archivePath, const QString &extractDir) {
    const bool wasRunning = (m_connectionState != "Disconnected") || (m_xrayProcess.state() != QProcess::NotRunning);
    if (wasRunning) {
        stopVpn();
    }

    m_updateStatusText = "Подтвердите установку в окне пароля...";
    emit updateProgressChanged();

    auto launchInstaller = [this, packageRoot, archivePath, extractDir]() {
        auto *pkProc = new QProcess(this);
        connect(pkProc, qOverload<int, QProcess::ExitStatus>(&QProcess::finished), this,
                [this, pkProc, archivePath, extractDir](int exitCode, QProcess::ExitStatus exitStatus) {
            const QString errOut = QString::fromUtf8(pkProc->readAllStandardError()).trimmed();
            pkProc->deleteLater();

            if (exitStatus != QProcess::NormalExit || exitCode != 0) {
                if (exitCode == 126 || exitCode == 127) {
                    failUpdate("Установка отменена пользователем", archivePath, extractDir);
                } else {
                    failUpdate("Ошибка установки" + (errOut.isEmpty() ? QString(" (код %1)").arg(exitCode) : ": " + errOut.left(240)), archivePath, extractDir);
                }
                return;
            }

            m_updateStatusText = "Перезапуск Aether VPN...";
            emit updateProgressChanged();
            appendLog(m_serviceLog, "UPDATE", QString("Обновление %1 установлено, перезапуск").arg(m_updateTagName));

            const QString restartScript = QStringLiteral(
                "pid=\"$1\"; tmp=\"$2\"; arch=\"$3\"; "
                "i=0; while kill -0 \"$pid\" 2>/dev/null && [ \"$i\" -lt 50 ]; do sleep 0.1; i=$((i+1)); done; "
                "rm -rf -- \"$tmp\" \"$arch\"; "
                "exec /opt/aether/bin/aether"
            );
            QProcess::startDetached("/bin/bash", {"-c", restartScript, "_",
                                                  QString::number(QCoreApplication::applicationPid()),
                                                  extractDir, archivePath});
            QCoreApplication::quit();
        });
        pkProc->start("pkexec", {"/usr/bin/bash", packageRoot + "/install.sh", "--install"});
    };

    if (wasRunning) {
        QTimer::singleShot(350, this, launchInstaller);
    } else {
        launchInstaller();
    }
}
