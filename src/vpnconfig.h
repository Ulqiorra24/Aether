#pragma once
#include <QByteArray>
#include <QJsonObject>
#include <QString>

namespace VpnConfig {
QString decodeSubscription(const QByteArray &data);
bool isValidVlessUri(const QString &uri);
QJsonObject vlessOutbound(const QString &uri, QString *error = nullptr);
}
