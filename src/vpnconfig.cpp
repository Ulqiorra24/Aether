#include "vpnconfig.h"
#include <QJsonArray>
#include <QJsonDocument>
#include <QRegularExpression>
#include <QUrl>
#include <QUrlQuery>
#include <QUuid>

QString VpnConfig::decodeSubscription(const QByteArray &data) {
    // Metadata is not Base64. Qt's permissive decoder otherwise corrupts the first URI.
    QStringList lines;
    for (QString line : QString::fromUtf8(data).remove(QChar(0xfeff)).split('\n')) {
        line = line.trimmed();
        if (!line.isEmpty() && !line.startsWith('#')) lines.append(line);
    }
    const QString payload = lines.join('\n');
    if (payload.startsWith("vless://")) return payload;
    const auto decoded = QByteArray::fromBase64Encoding(payload.toUtf8(), QByteArray::AbortOnBase64DecodingErrors);
    return decoded ? QString::fromUtf8(decoded.decoded).remove(QChar(0xfeff)) : QString();
}

bool VpnConfig::isValidVlessUri(const QString &uri) {
    QUrl url(uri.trimmed());
    return url.isValid() && url.scheme() == "vless" && !url.host().isEmpty() &&
           url.port() > 0 && url.port() <= 65535 && !QUuid(url.userName()).isNull();
}

QJsonObject VpnConfig::vlessOutbound(const QString &uri, QString *error) {
    auto fail = [error](const QString &text) {
        if (error) *error = text;
        return QJsonObject();
    };
    if (!isValidVlessUri(uri)) return fail(QStringLiteral("Выберите действующий сервер VLESS из подписки."));
    const QUrl url(uri);
    const QUrlQuery query(url);
    auto get = [&query](const QString &key, const QString &fallback = QString()) {
        return query.hasQueryItem(key) ? query.queryItemValue(key, QUrl::FullyDecoded) : fallback;
    };
    QString type = get("type", "tcp").toLower();
    if (type == "splithttp") type = "xhttp";
    const QString security = get("security", "none");
    QJsonObject stream{{"network", type}, {"security", security}};
    if (security == "reality") {
        if (get("pbk").isEmpty() || get("sni").isEmpty())
            return fail(QStringLiteral("В подписке отсутствуют параметры REALITY."));
        stream["realitySettings"] = QJsonObject{
            {"serverName", get("sni")}, {"fingerprint", get("fp", "chrome")},
            {"publicKey", get("pbk")}, {"shortId", get("sid")}, {"spiderX", get("spx", "/")}};
    } else if (security == "tls") {
        stream["tlsSettings"] = QJsonObject{{"serverName", get("sni", url.host())},
            {"fingerprint", get("fp", "chrome")}};
    } else if (security != "none") {
        return fail(QStringLiteral("Неподдерживаемая защита VLESS: ") + security);
    }
    if (type == "xhttp") {
        QJsonObject settings{{"path", get("path", "/")}, {"mode", get("mode", "auto")}};
        if (!get("host").isEmpty()) settings["host"] = get("host");
        if (!get("extra").isEmpty()) {
            QJsonParseError parseError;
            const auto doc = QJsonDocument::fromJson(get("extra").toUtf8(), &parseError);
            if (parseError.error != QJsonParseError::NoError || !doc.isObject())
                return fail(QStringLiteral("Некорректные параметры XHTTP extra в подписке."));
            settings["extra"] = doc.object();
        }
        stream["xhttpSettings"] = settings;
    } else if (type == "grpc") {
        stream["grpcSettings"] = QJsonObject{{"serviceName", get("serviceName")},
            {"authority", get("authority")}, {"multiMode", get("mode") == "multi"}};
    } else if (type == "ws") {
        stream["wsSettings"] = QJsonObject{{"path", get("path", "/")},
            {"headers", QJsonObject{{"Host", get("host", url.host())}}}};
    } else if (type != "tcp" && type != "raw") {
        return fail(QStringLiteral("Неподдерживаемый транспорт VLESS: ") + type);
    }
    QJsonObject user{{"id", url.userName()}, {"encryption", get("encryption", "none")}};
    if (!get("flow").isEmpty()) user["flow"] = get("flow");
    const QJsonObject server{{"address", url.host()}, {"port", url.port()}, {"users", QJsonArray{user}}};
    return {{"tag", "proxy"}, {"protocol", "vless"},
            {"settings", QJsonObject{{"vnext", QJsonArray{server}}}}, {"streamSettings", stream}};
}
