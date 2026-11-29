import QtQuick
import QtQuick.Controls
import QtQuick.Controls.Material
import QtQuick.Layouts

ApplicationWindow {
    id: win
    width: 980
    height: 680
    minimumWidth: 600
    minimumHeight: 580
    visible: true
    title: "Aether VPN"
    color: "#100C19"

    Material.theme: Material.Dark
    Material.accent: "#D0B5FF"
    Material.primary: "#D0B5FF"
    Material.background: "#100C19"

    property int activeTab: 0
    property string authErrorMessage: ""
    property string paymentErrorMessage: ""
    property bool showTrialDialog: false
    property bool showPaymentModal: false
    property bool showLogsModal: false
    property bool showSupportClearDialog: false
    property int selectedMonths: 1
    property int activeLogCategory: 0

    readonly property bool isTextInputFocused: win.activeFocusItem !== null && typeof win.activeFocusItem.insert === "function"

    Shortcut { sequence: "?"; enabled: !win.isTextInputFocused; context: Qt.ApplicationShortcut; onActivated: toast.show("Справка: Q — Выход, Space — Подключить/Отключить, Ctrl+R — Отчёт логов") }
    Shortcut { sequence: "Q"; enabled: !win.isTextInputFocused; context: Qt.ApplicationShortcut; onActivated: win.close() }
    Shortcut { sequence: "Space"; enabled: !win.isTextInputFocused; context: Qt.ApplicationShortcut; onActivated: backend.toggleConnection() }
    Shortcut { sequence: "Ctrl+R"; context: Qt.ApplicationShortcut; onActivated: backend.generateReport() }

    Connections {
        target: backend
        function onToastRequested(msg) {
            toast.show(msg)
        }
        function onAuthError(err) {
            win.authErrorMessage = err
        }
        function onPaymentError(err) {
            win.paymentErrorMessage = err
        }
        function onTrialCheckResult(available) {
            if (available) {
                win.showTrialDialog = true
            } else {
                win.showPaymentModal = true
            }
        }
        function onNewsListChanged() {
            if (win.activeTab === 2) {
                backend.markNewsRead()
            }
        }
    }

    // =========================================================================
    // 1. AUTH SCREEN
    // =========================================================================
    Rectangle {
        id: authScreen
        anchors.fill: parent
        visible: !backend.isLoggedIn

        gradient: Gradient {
            GradientStop { position: 0.0; color: "#1B1229" }
            GradientStop { position: 0.5; color: "#100C19" }
            GradientStop { position: 1.0; color: "#170D28" }
        }

        ColumnLayout {
            anchors.centerIn: parent
            width: Math.min(parent.width - 40, 480)
            spacing: 20

            // Logo & Title Header
            ColumnLayout {
                Layout.alignment: Qt.AlignHCenter
                spacing: 10

                Rectangle {
                    Layout.alignment: Qt.AlignHCenter
                    width: 76
                    height: 76
                    radius: 38
                    color: "#4C2876"
                    border.color: "#7041A4"
                    border.width: 1

                    Image {
                        anchors.centerIn: parent
                        source: "qrc:/aether_logo.svg"
                        sourceSize: Qt.size(48, 48)
                        width: 48
                        height: 48
                        smooth: true
                    }
                }

                Text {
                    Layout.alignment: Qt.AlignHCenter
                    text: "Aether"
                    color: "#F6F0FF"
                    font.pixelSize: 28
                    font.bold: true
                    font.letterSpacing: 1
                }

                Text {
                    Layout.alignment: Qt.AlignHCenter
                    text: "Личный кабинет VPN"
                    color: "#C1B6CF"
                    font.pixelSize: 13
                }
            }

            // Auth Card
            Rectangle {
                Layout.fillWidth: true
                implicitHeight: authCardColumn.implicitHeight + 40
                radius: 24
                color: "#1B1526"
                border.color: "#40334F"
                border.width: 1

                ColumnLayout {
                    id: authCardColumn
                    anchors.fill: parent
                    anchors.margins: 20
                    spacing: 16

                    property int authTab: 0 // 0: Login, 1: Register, 2: With Subscription

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 4

                        Repeater {
                            model: ["Вход", "Регистрация", "С подпиской"]

                            delegate: Rectangle {
                                Layout.fillWidth: true
                                height: 36
                                radius: 10
                                color: authCardColumn.authTab === index ? "#4C2876" : "#2B2239"
                                border.color: authCardColumn.authTab === index ? "#D0B5FF" : "transparent"

                                Text {
                                    anchors.centerIn: parent
                                    text: modelData
                                    color: authCardColumn.authTab === index ? "#F6F0FF" : "#897895"
                                    font.pixelSize: 12
                                    font.bold: authCardColumn.authTab === index
                                }

                                MouseArea {
                                    anchors.fill: parent
                                    onClicked: {
                                        authCardColumn.authTab = index
                                        win.authErrorMessage = ""
                                    }
                                }
                            }
                        }
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        height: 38
                        radius: 10
                        color: "#421820"
                        border.color: "#FF4757"
                        visible: win.authErrorMessage !== ""

                        Text {
                            anchors.centerIn: parent
                            text: win.authErrorMessage
                            color: "#FF4757"
                            font.pixelSize: 12
                            wrapMode: Text.WordWrap
                        }
                    }

                    ColumnLayout {
                        visible: backend.authChallengeId !== ""
                        Layout.fillWidth: true
                        spacing: 12

                        Text {
                            text: "Введите код подтверждения из письма:"
                            color: "#C1B6CF"
                            font.pixelSize: 13
                        }

                        TextField {
                            id: codeField
                            Layout.fillWidth: true
                            implicitHeight: 48
                            font.pixelSize: 14
                            color: "#F6F0FF"
                            leftPadding: 16
                            rightPadding: 16
                            verticalAlignment: Text.AlignVCenter

                            Text {
                                anchors.left: parent.left
                                anchors.leftMargin: 16
                                anchors.verticalCenter: parent.verticalCenter
                                text: "Код подтверждения"
                                color: "#81718F"
                                font.pixelSize: 14
                                visible: !codeField.text
                            }

                            background: Rectangle {
                                color: "#2B2239"
                                radius: 12
                                border.color: codeField.activeFocus ? "#D0B5FF" : "#40334F"
                                border.width: 1
                            }
                        }

                        Button {
                            Layout.fillWidth: true
                            height: 46
                            contentItem: Text {
                                text: backend.isAuthLoading ? "Проверка..." : "Подтвердить код"
                                color: "#301451"
                                font.bold: true
                                horizontalAlignment: Text.AlignHCenter
                                verticalAlignment: Text.AlignVCenter
                            }
                            background: Rectangle { color: "#D0B5FF"; radius: 12 }
                            onClicked: backend.confirmCode(backend.authChallengeId, codeField.text)
                        }
                    }

                    // TAB 0: LOGIN
                    ColumnLayout {
                        visible: authCardColumn.authTab === 0 && backend.authChallengeId === ""
                        Layout.fillWidth: true
                        spacing: 14

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text {
                                text: "Логин или Email"
                                color: "#C1B6CF"
                                font.pixelSize: 12
                                font.bold: true
                            }
                            TextField {
                                id: loginEmail
                                Layout.fillWidth: true
                                implicitHeight: 48
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter

                                Text {
                                    anchors.left: parent.left
                                    anchors.leftMargin: 16
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "Введите логин или email"
                                    color: "#81718F"
                                    font.pixelSize: 14
                                    visible: !loginEmail.text
                                }

                                background: Rectangle {
                                    color: "#2B2239"
                                    radius: 12
                                    border.color: loginEmail.activeFocus ? "#D0B5FF" : "#40334F"
                                    border.width: 1
                                }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text {
                                text: "Пароль"
                                color: "#C1B6CF"
                                font.pixelSize: 12
                                font.bold: true
                            }
                            TextField {
                                id: loginPass
                                Layout.fillWidth: true
                                implicitHeight: 48
                                echoMode: TextInput.Password
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter

                                Text {
                                    anchors.left: parent.left
                                    anchors.leftMargin: 16
                                    anchors.verticalCenter: parent.verticalCenter
                                    text: "Введите пароль"
                                    color: "#81718F"
                                    font.pixelSize: 14
                                    visible: !loginPass.text
                                }

                                background: Rectangle {
                                    color: "#2B2239"
                                    radius: 12
                                    border.color: loginPass.activeFocus ? "#D0B5FF" : "#40334F"
                                    border.width: 1
                                }
                                onAccepted: loginBtn.clicked()
                            }
                        }

                        Button {
                            id: loginBtn
                            Layout.fillWidth: true
                            height: 46
                            enabled: !backend.isAuthLoading

                            contentItem: Text {
                                text: backend.isAuthLoading ? "Вход..." : "Войти"
                                color: "#301451"
                                font.bold: true
                                font.pixelSize: 14
                                horizontalAlignment: Text.AlignHCenter
                                verticalAlignment: Text.AlignVCenter
                            }

                            background: Rectangle {
                                color: "#D0B5FF"
                                radius: 12
                            }

                            onClicked: backend.login(loginEmail.text, loginPass.text)
                        }
                    }

                    // TAB 1: REGISTER
                    ColumnLayout {
                        visible: authCardColumn.authTab === 1 && backend.authChallengeId === ""
                        Layout.fillWidth: true
                        spacing: 12

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text { text: "Логин"; color: "#C1B6CF"; font.pixelSize: 12; font.bold: true }
                            TextField {
                                id: regLogin
                                Layout.fillWidth: true
                                implicitHeight: 46
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter
                                Text {
                                    anchors.left: parent.left; anchors.leftMargin: 16; anchors.verticalCenter: parent.verticalCenter
                                    text: "Придумайте логин"; color: "#81718F"; font.pixelSize: 14; visible: !regLogin.text
                                }
                                background: Rectangle { color: "#2B2239"; radius: 12; border.color: regLogin.activeFocus ? "#D0B5FF" : "#40334F"; border.width: 1 }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text { text: "Email"; color: "#C1B6CF"; font.pixelSize: 12; font.bold: true }
                            TextField {
                                id: regEmail
                                Layout.fillWidth: true
                                implicitHeight: 46
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter
                                Text {
                                    anchors.left: parent.left; anchors.leftMargin: 16; anchors.verticalCenter: parent.verticalCenter
                                    text: "Ваш адрес e-mail"; color: "#81718F"; font.pixelSize: 14; visible: !regEmail.text
                                }
                                background: Rectangle { color: "#2B2239"; radius: 12; border.color: regEmail.activeFocus ? "#D0B5FF" : "#40334F"; border.width: 1 }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text { text: "Пароль"; color: "#C1B6CF"; font.pixelSize: 12; font.bold: true }
                            TextField {
                                id: regPass
                                Layout.fillWidth: true
                                implicitHeight: 46
                                echoMode: TextInput.Password
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter
                                Text {
                                    anchors.left: parent.left; anchors.leftMargin: 16; anchors.verticalCenter: parent.verticalCenter
                                    text: "Придумайте пароль"; color: "#81718F"; font.pixelSize: 14; visible: !regPass.text
                                }
                                background: Rectangle { color: "#2B2239"; radius: 12; border.color: regPass.activeFocus ? "#D0B5FF" : "#40334F"; border.width: 1 }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text { text: "Повторите пароль"; color: "#C1B6CF"; font.pixelSize: 12; font.bold: true }
                            TextField {
                                id: regConfirmPass
                                Layout.fillWidth: true
                                implicitHeight: 46
                                echoMode: TextInput.Password
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter
                                Text {
                                    anchors.left: parent.left; anchors.leftMargin: 16; anchors.verticalCenter: parent.verticalCenter
                                    text: "Повторите пароль"; color: "#81718F"; font.pixelSize: 14; visible: !regConfirmPass.text
                                }
                                background: Rectangle { color: "#2B2239"; radius: 12; border.color: regConfirmPass.activeFocus ? "#D0B5FF" : "#40334F"; border.width: 1 }
                                onAccepted: regBtn.clicked()
                            }
                        }

                        Button {
                            id: regBtn
                            Layout.fillWidth: true
                            height: 46
                            enabled: !backend.isAuthLoading

                            contentItem: Text {
                                text: backend.isAuthLoading ? "Регистрация..." : "Зарегистрироваться"
                                color: "#301451"
                                font.bold: true
                                font.pixelSize: 14
                                horizontalAlignment: Text.AlignHCenter
                                verticalAlignment: Text.AlignVCenter
                            }

                            background: Rectangle {
                                color: "#D0B5FF"
                                radius: 12
                            }

                            onClicked: backend.registerUser(regLogin.text, regEmail.text, regPass.text, regConfirmPass.text)
                        }
                    }

                    // TAB 2: WITH SUBSCRIPTION / KEY
                    ColumnLayout {
                        visible: authCardColumn.authTab === 2 && backend.authChallengeId === ""
                        Layout.fillWidth: true
                        spacing: 12

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text { text: "Логин или Email"; color: "#C1B6CF"; font.pixelSize: 12; font.bold: true }
                            TextField {
                                id: subLogin
                                Layout.fillWidth: true
                                implicitHeight: 46
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter
                                Text {
                                    anchors.left: parent.left; anchors.leftMargin: 16; anchors.verticalCenter: parent.verticalCenter
                                    text: "Ваш логин или email"; color: "#81718F"; font.pixelSize: 14; visible: !subLogin.text
                                }
                                background: Rectangle { color: "#2B2239"; radius: 12; border.color: subLogin.activeFocus ? "#D0B5FF" : "#40334F"; border.width: 1 }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text { text: "Пароль"; color: "#C1B6CF"; font.pixelSize: 12; font.bold: true }
                            TextField {
                                id: subPass
                                Layout.fillWidth: true
                                implicitHeight: 46
                                echoMode: TextInput.Password
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter
                                Text {
                                    anchors.left: parent.left; anchors.leftMargin: 16; anchors.verticalCenter: parent.verticalCenter
                                    text: "Ваш пароль"; color: "#81718F"; font.pixelSize: 14; visible: !subPass.text
                                }
                                background: Rectangle { color: "#2B2239"; radius: 12; border.color: subPass.activeFocus ? "#D0B5FF" : "#40334F"; border.width: 1 }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 4
                            Text { text: "Ключ подписки / Sub ID"; color: "#C1B6CF"; font.pixelSize: 12; font.bold: true }
                            TextField {
                                id: subKey
                                Layout.fillWidth: true
                                implicitHeight: 46
                                font.pixelSize: 14
                                color: "#F6F0FF"
                                leftPadding: 16
                                rightPadding: 16
                                verticalAlignment: Text.AlignVCenter
                                Text {
                                    anchors.left: parent.left; anchors.leftMargin: 16; anchors.verticalCenter: parent.verticalCenter
                                    text: "Введите ключ подписки"; color: "#81718F"; font.pixelSize: 14; visible: !subKey.text
                                }
                                background: Rectangle { color: "#2B2239"; radius: 12; border.color: subKey.activeFocus ? "#D0B5FF" : "#40334F"; border.width: 1 }
                                onAccepted: subBtn.clicked()
                            }
                        }

                        Button {
                            id: subBtn
                            Layout.fillWidth: true
                            height: 46
                            enabled: !backend.isAuthLoading

                            contentItem: Text {
                                text: backend.isAuthLoading ? "Активация..." : "Активировать подписку"
                                color: "#301451"
                                font.bold: true
                                font.pixelSize: 14
                                horizontalAlignment: Text.AlignHCenter
                                verticalAlignment: Text.AlignVCenter
                            }

                            background: Rectangle {
                                color: "#D0B5FF"
                                radius: 12
                            }

                            onClicked: backend.loginWithSub(subLogin.text, subPass.text, subKey.text)
                        }
                    }
                }
            }
        }
    }

    // =========================================================================
    // 2. MAIN WORKSPACE
    // =========================================================================
    RowLayout {
        anchors.fill: parent
        spacing: 0
        visible: backend.isLoggedIn

        // SIDEBAR
        Rectangle {
            Layout.fillHeight: true
            Layout.preferredWidth: Math.min(230, Math.max(150, win.width * 0.24))
            Layout.minimumWidth: Layout.preferredWidth
            Layout.maximumWidth: Layout.preferredWidth
            color: "#1B1526"

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: win.width < 760 ? 8 : 16
                spacing: 16

                RowLayout {
                    spacing: win.width < 760 ? 6 : 12
                    Layout.alignment: Qt.AlignVCenter

                    Image {
                        source: "qrc:/aether_logo.svg"
                        sourceSize: Qt.size(width, height)
                        width: win.width < 760 ? 30 : 42
                        height: width
                        smooth: true
                    }

                    ColumnLayout {
                        spacing: 2
                        Text {
                            text: "AETHER"
                            color: "#F6F0FF"
                            font.pixelSize: 18
                            font.bold: true
                        }
                        Text {
                            text: "VPN Linux Edition"
                            color: "#C1B6CF"
                            font.pixelSize: 11
                        }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    height: 1
                    color: "#40334F"
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 6

                    Repeater {
                        model: [
                            { idx: 0, icon: "⚡", label: "Главная", badge: 0 },
                            { idx: 1, icon: "🌐", label: "Серверы", badge: 0 },
                            { idx: 2, icon: "📰", label: "Новости", badge: backend.unreadNewsCount },
                            { idx: 3, icon: "💬", label: "Поддержка", badge: 0 },
                            { idx: 4, icon: "👤", label: "Профиль", badge: 0 },
                            { idx: 5, icon: "⚙️", label: "Настройки", badge: 0 }
                        ]

                        delegate: Rectangle {
                            Layout.fillWidth: true
                            height: 44
                            radius: 12
                            color: win.activeTab === modelData.idx ? "#4C2876" : (mouseAreaNav.containsMouse ? "#2B2239" : "transparent")

                            MouseArea {
                                id: mouseAreaNav
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: {
                                    win.activeTab = modelData.idx
                                    if (modelData.idx === 2) {
                                        backend.markNewsRead()
                                        backend.fetchNews()
                                    }
                                }
                            }

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 12
                                anchors.rightMargin: 12
                                spacing: 10

                                Text {
                                    text: modelData.icon
                                    font.pixelSize: 16
                                    color: win.activeTab === modelData.idx ? "#D0B5FF" : "#F6F0FF"
                                }

                                Text {
                                    text: modelData.label
                                    Layout.fillWidth: true
                                    font.pixelSize: 14
                                    font.bold: win.activeTab === modelData.idx
                                    color: win.activeTab === modelData.idx ? "#F6F0FF" : "#C1B6CF"
                                }

                                Rectangle {
                                    visible: modelData.badge > 0
                                    width: 20
                                    height: 20
                                    radius: 10
                                    color: "#FF4757"
                                    Text {
                                        anchors.centerIn: parent
                                        text: modelData.badge
                                        color: "white"
                                        font.pixelSize: 10
                                        font.bold: true
                                    }
                                }
                            }
                        }
                    }
                }

                Item { Layout.fillHeight: true }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: sidebarFooterCol.implicitHeight + 20
                    radius: 12
                    color: "#2B2239"

                    ColumnLayout {
                        id: sidebarFooterCol
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 8

                        Rectangle {
                            Layout.fillWidth: true
                            implicitHeight: updateBadgeRow.implicitHeight + 10
                            radius: 8
                            color: "#223244"
                            border.color: "#53E5EF"
                            border.width: 1
                            visible: backend.hasPendingUpdateBanner

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: backend.openUpdateDialog()
                            }

                            RowLayout {
                                id: updateBadgeRow
                                anchors.fill: parent
                                anchors.leftMargin: 8
                                anchors.rightMargin: 8
                                spacing: 6

                                Rectangle {
                                    width: 7
                                    height: 7
                                    radius: 3.5
                                    color: "#53E5EF"
                                }

                                Text {
                                    Layout.fillWidth: true
                                    text: "Вышло обновление " + backend.latestAvailableTag
                                    color: "#53E5EF"
                                    font.pixelSize: 10
                                    font.bold: true
                                    elide: Text.ElideRight
                                }
                            }
                        }

                        ColumnLayout {
                            Layout.fillWidth: true
                            spacing: 2

                            Text {
                                Layout.fillWidth: true
                                text: "Aether · " + backend.appVersion
                                color: "#C1B6CF"
                                font.pixelSize: 11
                                font.bold: true
                                horizontalAlignment: Text.AlignLeft
                                elide: Text.ElideRight
                            }

                            Text {
                                Layout.fillWidth: true
                                text: "Ядро Xray · " + backend.coreVersion.replace("Xray-core ", "")
                                color: "#81718F"
                                font.pixelSize: 10
                                horizontalAlignment: Text.AlignLeft
                                elide: Text.ElideRight
                            }
                        }

                        Rectangle {
                            Layout.fillWidth: true
                            height: 1
                            color: "#40334F"
                        }

                        RowLayout {
                            Layout.fillWidth: true
                            spacing: 10

                            Rectangle {
                                width: 10
                                height: 10
                                radius: 5
                                color: backend.isConnected ? "#2ED573" : (backend.connectionState === "Connecting" ? "#FFA500" : "#FF4757")
                            }

                            ColumnLayout {
                                Layout.fillWidth: true
                                spacing: 1
                                Text {
                                    Layout.fillWidth: true
                                    text: backend.isConnected ? "Подключено" : (backend.connectionState === "Connecting" ? "Подключение..." : "Отключен")
                                    color: "#F6F0FF"
                                    font.pixelSize: 12
                                    font.bold: true
                                    horizontalAlignment: Text.AlignLeft
                                    elide: Text.ElideRight
                                }
                                Text {
                                    Layout.fillWidth: true
                                    text: backend.isConnected ? backend.uptimeFormatted : "Готов к работе"
                                    color: "#C1B6CF"
                                    font.pixelSize: 10
                                    horizontalAlignment: Text.AlignLeft
                                    elide: Text.ElideRight
                                }
                            }
                        }
                    }
                }
            }
        }

        Rectangle {
            Layout.fillHeight: true
            width: 1
            color: "#40334F"
        }

        // CONTENT AREA
        StackLayout {
            Layout.fillWidth: true
            Layout.fillHeight: true
            currentIndex: win.activeTab

            // TAB 0: HOME / DASHBOARD (Matching Android MainScreen.kt 1:1)
            Item {
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: win.height < 640 ? 20 : 28
                    spacing: win.height < 640 ? 10 : 20

                    // Top Status Pill (e.g. • Соединение защищено / • Ваше личное пространство)
                    Rectangle {
                        Layout.alignment: Qt.AlignHCenter
                        height: 32
                        implicitWidth: topPillRow.implicitWidth + 24
                        radius: 16
                        color: "#2B2239"
                        border.color: "#40334F"

                        RowLayout {
                            id: topPillRow
                            anchors.centerIn: parent
                            spacing: 8

                            Rectangle {
                                width: 8
                                height: 8
                                radius: 4
                                color: backend.isConnected ? "#2ED573" : "#D0B5FF"
                            }

                            Text {
                                text: backend.isConnected ? "Соединение защищено" : "Ваше личное пространство"
                                color: "#F6F0FF"
                                font.pixelSize: 13
                                font.bold: true
                            }
                        }
                    }

                    Item { Layout.fillHeight: true }

                    // Central Connect Shield Rings
                    ColumnLayout {
                        Layout.alignment: Qt.AlignHCenter
                        spacing: 16

                        Rectangle {
                            id: shieldRingOuter
                            Layout.alignment: Qt.AlignHCenter
                            width: win.height < 640 ? 164 : 200
                            height: width
                            radius: width / 2
                            color: "transparent"
                            border.color: backend.isConnected ? "#2ED573" : "#302244"
                            border.width: 2

                            Rectangle {
                                anchors.centerIn: parent
                                width: parent.width * 0.8
                                height: width
                                radius: width / 2
                                color: backend.isConnected ? "#103828" : "#221A33"
                                border.color: backend.isConnected ? "#2ED573" : "#4C2876"
                                border.width: 2

                                MouseArea {
                                    anchors.fill: parent
                                    hoverEnabled: true
                                    onClicked: backend.toggleConnection()
                                }

                                Image {
                                    anchors.centerIn: parent
                                    source: "qrc:/aether_logo.svg"
                                    sourceSize: Qt.size(68, 68)
                                    width: 68
                                    height: 68
                                    smooth: true
                                }
                            }
                        }

                        ColumnLayout {
                            Layout.alignment: Qt.AlignHCenter
                            spacing: 4

                            Text {
                                Layout.alignment: Qt.AlignHCenter
                                text: backend.isConnected ? "Вы подключены" : "Готовы к подключению"
                                color: "#F6F0FF"
                                font.pixelSize: 22
                                font.bold: true
                            }

                            Text {
                                Layout.alignment: Qt.AlignHCenter
                                text: backend.isConnected ? "Готов к подключению (" + backend.availableNodesCount + " узлов)" : "VPN отключён"
                                color: "#C1B6CF"
                                font.pixelSize: 13
                            }
                        }

                        // Days Remaining Pill with Refresh Button
                        RowLayout {
                            Layout.alignment: Qt.AlignHCenter
                            spacing: 8

                            Rectangle {
                                height: 36
                                implicitWidth: daysRow.implicitWidth + 24
                                radius: 18
                                color: "#2B2239"
                                border.color: "#40334F"

                                RowLayout {
                                    id: daysRow
                                    anchors.centerIn: parent
                                    spacing: 8

                                    Rectangle { width: 8; height: 8; radius: 4; color: "#D0B5FF" }

                                    Text {
                                        text: "Осталось дней: " + backend.subExpireDays
                                        color: "#F6F0FF"
                                        font.pixelSize: 13
                                        font.bold: true
                                    }
                                }
                            }

                            Rectangle {
                                width: 36
                                height: 36
                                radius: 18
                                color: "#2B2239"
                                border.color: "#40334F"

                                Text {
                                    anchors.centerIn: parent
                                    text: "🔄"
                                    font.pixelSize: 15
                                }

                                MouseArea {
                                    anchors.fill: parent
                                    onClicked: backend.fetchSubscription()
                                }
                            }
                        }
                    }

                    Item { Layout.fillHeight: true }

                    // Bottom Card: "СКОРОСТЬ СЕТИ"
                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: speedCardCol.implicitHeight + 32
                        radius: 20
                        color: "#1B1526"
                        border.color: "#40334F"

                        ColumnLayout {
                            id: speedCardCol
                            anchors.fill: parent
                            anchors.margins: 16
                            spacing: 16

                            // Header
                            RowLayout {
                                Layout.fillWidth: true

                                Rectangle {
                                    width: 36
                                    height: 36
                                    radius: 10
                                    color: "#4C2876"

                                    Text {
                                        anchors.centerIn: parent
                                        text: "⇅"
                                        color: "#D0B5FF"
                                        font.pixelSize: 18
                                        font.bold: true
                                    }
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    spacing: 2
                                    Text {
                                        text: "СКОРОСТЬ СЕТИ"
                                        color: "#C1B6CF"
                                        font.pixelSize: 11
                                        font.bold: true
                                        font.letterSpacing: 1
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        wrapMode: Text.Wrap
                                        text: "Сервер: " + backend.selectedServer
                                        color: "#F6F0FF"
                                        font.pixelSize: 13
                                        font.bold: true
                                    }
                                }

                                Rectangle {
                                    height: 32
                                    implicitWidth: 100
                                    radius: 10
                                    color: "#2B2239"

                                    Text {
                                        anchors.centerIn: parent
                                        text: "Серверы >"
                                        color: "#D0B5FF"
                                        font.pixelSize: 12
                                        font.bold: true
                                    }

                                    MouseArea {
                                        anchors.fill: parent
                                        onClicked: win.activeTab = 1
                                    }
                                }
                            }

                            // 2 Stat Boxes Row (Download & Upload)
                            RowLayout {
                                Layout.fillWidth: true
                                spacing: 12
                                uniformCellSizes: true

                                // Stat 1: Download
                                Rectangle {
                                    Layout.fillWidth: true
                                    height: 64
                                    radius: 12
                                    color: "#2B2239"

                                    ColumnLayout {
                                        anchors.centerIn: parent
                                        spacing: 4
                                        RowLayout {
                                            spacing: 4
                                            Text { text: "↓"; color: "#2ED573"; font.pixelSize: 12; font.bold: true }
                                            Text { text: "Загрузка"; color: "#C1B6CF"; font.pixelSize: 11 }
                                        }
                                        Text {
                                            text: backend.isConnected ? backend.downSpeedStr : "0 Б/с"
                                            color: "#F6F0FF"
                                            font.pixelSize: 14
                                            font.bold: true
                                        }
                                    }
                                }

                                // Stat 2: Upload
                                Rectangle {
                                    Layout.fillWidth: true
                                    height: 64
                                    radius: 12
                                    color: "#2B2239"

                                    ColumnLayout {
                                        anchors.centerIn: parent
                                        spacing: 4
                                        RowLayout {
                                            spacing: 4
                                            Text { text: "↑"; color: "#D0B5FF"; font.pixelSize: 12; font.bold: true }
                                            Text { text: "Отдача"; color: "#C1B6CF"; font.pixelSize: 11 }
                                        }
                                        Text {
                                            text: backend.isConnected ? backend.upSpeedStr : "0 Б/с"
                                            color: "#F6F0FF"
                                            font.pixelSize: 14
                                            font.bold: true
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // TAB 1: SERVERS
            Item {
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 24
                    spacing: 16

                    RowLayout {
                        Layout.fillWidth: true

                        ColumnLayout {
                            spacing: 2
                            Text {
                                text: "Серверы"
                                color: "#F6F0FF"
                                font.pixelSize: 22
                                font.bold: true
                            }
                            Text {
                                text: backend.isSmartMode ? "Выбор локации (" + backend.availableNodesCount + " узлов доступно · " + backend.userEmail.split("@")[0] + ")"
                                                          : "Все серверы (Pro) (" + backend.availableNodesCount + " узлов доступно · " + backend.userEmail.split("@")[0] + ")"
                                color: "#C1B6CF"
                                font.pixelSize: 12
                            }
                        }

                        Item { Layout.fillWidth: true }

                        Rectangle {
                            width: 36
                            height: 36
                            radius: 18
                            color: "#2B2239"
                            border.color: "#40334F"

                            Text {
                                anchors.centerIn: parent
                                text: "🔄"
                                font.pixelSize: 16
                            }

                            MouseArea {
                                anchors.fill: parent
                                onClicked: backend.fetchSubscription()
                            }
                        }
                    }

                    RowLayout {
                        Layout.fillWidth: true
                        spacing: 10

                        Rectangle {
                            implicitWidth: 150
                            height: 38
                            radius: 12
                            color: backend.isSmartMode ? "#4C2876" : "#2B2239"
                            border.color: backend.isSmartMode ? "#D0B5FF" : "transparent"

                            Text {
                                anchors.centerIn: parent
                                text: "Умный режим"
                                color: backend.isSmartMode ? "#F6F0FF" : "#897895"
                                font.pixelSize: 13
                                font.bold: backend.isSmartMode
                            }

                            MouseArea {
                                anchors.fill: parent
                                onClicked: backend.isSmartMode = true
                            }
                        }

                        Rectangle {
                            implicitWidth: 170
                            height: 38
                            radius: 12
                            color: !backend.isSmartMode ? "#4C2876" : "#2B2239"
                            border.color: !backend.isSmartMode ? "#D0B5FF" : "transparent"

                            Text {
                                anchors.centerIn: parent
                                text: "Все протоколы (Pro)"
                                color: !backend.isSmartMode ? "#F6F0FF" : "#897895"
                                font.pixelSize: 13
                                font.bold: !backend.isSmartMode
                            }

                            MouseArea {
                                anchors.fill: parent
                                onClicked: backend.isSmartMode = false
                            }
                        }
                    }

                    ListView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        spacing: 10
                        clip: true
                        model: backend.serverList

                        delegate: Rectangle {
                            width: ListView.view.width
                            height: 64
                            radius: 14
                            color: backend.selectedServer === modelData.name ? "#4C2876" : "#1B1526"
                            border.color: backend.selectedServer === modelData.name ? "#D0B5FF" : "#40334F"
                            border.width: backend.selectedServer === modelData.name ? 2 : 1

                            MouseArea {
                                anchors.fill: parent
                                onClicked: backend.selectedServer = modelData.name
                            }

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16
                                spacing: 12

                                Rectangle {
                                    Layout.alignment: Qt.AlignVCenter
                                    width: 10
                                    height: 10
                                    radius: 5
                                    color: "#2ED573"
                                }

                                Item {
                                    Layout.alignment: Qt.AlignVCenter
                                    Layout.preferredWidth: 32
                                    implicitWidth: 32
                                    height: 32

                                    Text {
                                        anchors.centerIn: parent
                                        text: modelData.flagIcon || "🌐"
                                        font.pixelSize: 20
                                        horizontalAlignment: Text.AlignHCenter
                                        verticalAlignment: Text.AlignVCenter
                                    }
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    Layout.alignment: Qt.AlignVCenter
                                    spacing: 2

                                    Text {
                                        text: modelData.cleanTitle || modelData.name
                                        color: "#F6F0FF"
                                        font.pixelSize: 15
                                        font.bold: backend.selectedServer === modelData.name
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }

                                    Text {
                                        text: modelData.subtext || ""
                                        color: "#C1B6CF"
                                        font.pixelSize: 12
                                        visible: text !== ""
                                        elide: Text.ElideRight
                                        Layout.fillWidth: true
                                    }
                                }

                                Text {
                                    Layout.alignment: Qt.AlignVCenter
                                    Layout.preferredWidth: 80
                                    horizontalAlignment: Text.AlignRight
                                    text: modelData.ping + " мс"
                                    color: "#2ED573"
                                    font.pixelSize: 13
                                    font.bold: true
                                }

                                Rectangle {
                                    Layout.alignment: Qt.AlignVCenter
                                    width: 20
                                    height: 20
                                    radius: 10
                                    color: backend.selectedServer === modelData.name ? "#D0B5FF" : "transparent"
                                    border.color: "#D0B5FF"
                                    border.width: 2

                                    Rectangle {
                                        anchors.centerIn: parent
                                        width: 8
                                        height: 8
                                        radius: 4
                                        color: "#301451"
                                        visible: backend.selectedServer === modelData.name
                                    }
                                }
                            }
                        }
                    }
                }
            }

            // TAB 2: NEWS
            Item {
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 24
                    spacing: 16

                    Text {
                        text: "Новости и важные обновления"
                        color: "#F6F0FF"
                        font.pixelSize: 20
                        font.bold: true
                    }

                    ListView {
                        Layout.fillWidth: true
                        Layout.fillHeight: true
                        spacing: 12
                        clip: true
                        model: backend.newsList

                        delegate: Rectangle {
                            width: ListView.view.width
                            implicitHeight: newsCol.implicitHeight + 28
                            radius: 14
                            color: "#1B1526"
                            border.color: "#40334F"

                            ColumnLayout {
                                id: newsCol
                                anchors.fill: parent
                                anchors.margins: 14
                                spacing: 8

                                RowLayout {
                                    Layout.fillWidth: true
                                    Text {
                                        text: modelData.title || "Анонс Aether"
                                        color: "#D0B5FF"
                                        font.pixelSize: 15
                                        font.bold: true
                                    }
                                    Item { Layout.fillWidth: true }
                                    Text {
                                        text: modelData.date || ""
                                        color: "#81718F"
                                        font.pixelSize: 12
                                    }
                                }

                                Text {
                                    text: modelData.text || modelData.content || ""
                                    color: "#F6F0FF"
                                    font.pixelSize: 14
                                    wrapMode: Text.WordWrap
                                    Layout.fillWidth: true
                                }
                            }
                        }
                    }
                }
            }

            // TAB 3: SUPPORT CHAT
            Item {
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 24
                    spacing: 14

                    // Header Row with Title & Trash Icon Button
                    RowLayout {
                        Layout.fillWidth: true

                        Text {
                            text: "Поддержка"
                            color: "#F6F0FF"
                            font.pixelSize: 22
                            font.bold: true
                        }

                        Item { Layout.fillWidth: true }

                        // Clear Chat Trash Icon Button
                        Rectangle {
                            width: 38
                            height: 38
                            radius: 19
                            color: "#2B2239"
                            border.color: "#40334F"
                            visible: backend.supportMessages.length > 0

                            Text {
                                anchors.centerIn: parent
                                text: "🗑️"
                                font.pixelSize: 16
                            }

                            MouseArea {
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: win.showSupportClearDialog = true
                            }
                        }
                    }

                    Item {
                        Layout.fillWidth: true
                        Layout.fillHeight: true

                        Text {
                            anchors.centerIn: parent
                            width: Math.min(parent.width - 32, 420)
                            visible: backend.supportMessages.length === 0
                            text: "Задайте вопрос поддержке, и администратор ответит вам здесь."
                            color: "#81718F"
                            font.pixelSize: 14
                            horizontalAlignment: Text.AlignHCenter
                            wrapMode: Text.WordWrap
                        }

                        ListView {
                            id: chatList
                            anchors.fill: parent
                            spacing: 12
                            clip: true
                            model: backend.supportMessages

                            onCountChanged: Qt.callLater(function() { chatList.positionViewAtEnd() })

                            Connections {
                                target: win
                                function onActiveTabChanged() {
                                    if (win.activeTab === 3) {
                                        Qt.callLater(function() { chatList.positionViewAtEnd() })
                                    }
                                }
                            }

                            delegate: Rectangle {
                                width: chatList.width
                                height: msgText.implicitHeight + 24
                                color: "transparent"

                                Rectangle {
                                    anchors.right: modelData.sender === "user" ? parent.right : undefined
                                    anchors.left: modelData.sender !== "user" ? parent.left : undefined
                                    width: Math.min(parent.width * 0.7, msgText.implicitWidth + 28)
                                    height: parent.height
                                    radius: 16
                                    color: modelData.sender === "user" ? "#4C2876" : "#2B2239"

                                    Text {
                                        id: msgText
                                        anchors.centerIn: parent
                                        width: parent.width - 28
                                        text: modelData.text || modelData.message || ""
                                        color: "#F6F0FF"
                                        font.pixelSize: 14
                                        wrapMode: Text.WordWrap
                                    }
                                }
                            }
                        }
                    }

                    // Rounded Input Bar & Purple Send Button
                    RowLayout {
                        id: supportInputRow
                        Layout.fillWidth: true
                        spacing: 12

                        function sendCurrentMessage() {
                            const msg = chatInput.text.trim()
                            if (msg !== "") {
                                backend.sendSupportMessage(msg)
                                chatInput.text = ""
                                Qt.callLater(function() { chatList.positionViewAtEnd() })
                            }
                        }

                        TextField {
                            id: chatInput
                            Layout.fillWidth: true
                            placeholderText: "Введите сообщение..."
                            font.pixelSize: 14
                            color: "#F6F0FF"
                            placeholderTextColor: "#81718F"
                            leftPadding: 18
                            rightPadding: 18
                            background: Rectangle {
                                color: "#1B1526"
                                radius: 22
                                border.color: chatInput.activeFocus ? "#D0B5FF" : "#40334F"
                                border.width: 1.5
                            }
                            onAccepted: supportInputRow.sendCurrentMessage()
                        }

                        Rectangle {
                            width: 44
                            height: 44
                            radius: 22
                            color: "#D0B5FF"

                            Text {
                                anchors.centerIn: parent
                                text: "➢"
                                color: "#301451"
                                font.pixelSize: 18
                                font.bold: true
                            }

                            MouseArea {
                                id: sendBtnArea
                                anchors.fill: parent
                                cursorShape: Qt.PointingHandCursor
                                onClicked: supportInputRow.sendCurrentMessage()
                            }
                        }
                    }
                }
            }

            // TAB 4: PROFILE
            Item {
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 24
                    spacing: 20

                    Text {
                        text: "Ваш профиль и тариф"
                        color: "#F6F0FF"
                        font.pixelSize: 20
                        font.bold: true
                    }

                    Rectangle {
                        Layout.fillWidth: true
                        implicitHeight: profileFields.implicitHeight + 40
                        radius: 16
                        color: "#1B1526"
                        border.color: "#40334F"

                        ColumnLayout {
                            id: profileFields
                            anchors.fill: parent
                            anchors.margins: 20
                            spacing: 12

                            RowLayout {
                                Text { text: "Пользователь:"; color: "#C1B6CF"; font.pixelSize: 14 }
                                Text { Layout.fillWidth: true; wrapMode: Text.Wrap; text: backend.userEmail; color: "#F6F0FF"; font.pixelSize: 15; font.bold: true }
                            }

                            RowLayout {
                                Text { text: "Статус подписки:"; color: "#C1B6CF"; font.pixelSize: 14 }
                                Text {
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    text: backend.isSubActive ? "Активна (Осталось " + backend.subExpireDays + " дней)" : "Истекла"
                                    color: backend.isSubActive ? "#2ED573" : "#FF4757"
                                    font.pixelSize: 15
                                    font.bold: true
                                }
                            }

                            GridLayout {
                                Layout.fillWidth: true
                                columns: width >= 480 ? 2 : 1
                                columnSpacing: 14
                                rowSpacing: 8

                                Button {
                                    Layout.fillWidth: true
                                    text: "Продлить / Купить подписку"
                                    contentItem: Text {
                                        text: "Продлить / Купить подписку"
                                        color: "#301451"
                                        font.bold: true
                                        horizontalAlignment: Text.AlignHCenter
                                        verticalAlignment: Text.AlignVCenter
                                    }
                                    background: Rectangle {
                                        color: "#D0B5FF"
                                        radius: 12
                                    }
                                    onClicked: {
                                        win.paymentErrorMessage = ""
                                        backend.checkTrialAvailable()
                                    }
                                }

                                Button {
                                    Layout.fillWidth: true
                                    text: "Выйти из аккаунта"
                                    contentItem: Text {
                                        text: "Выйти из аккаунта"
                                        color: "#F6F0FF"
                                        font.bold: true
                                        horizontalAlignment: Text.AlignHCenter
                                        verticalAlignment: Text.AlignVCenter
                                    }
                                    background: Rectangle {
                                        color: "#2B2239"
                                        border.color: "#40334F"
                                        radius: 12
                                    }
                                    onClicked: backend.logout()
                                }
                            }
                        }
                    }
                }
            }

            // TAB 5: SETTINGS
            Item {
                ColumnLayout {
                    anchors.fill: parent
                    anchors.margins: 24
                    spacing: 20

                    Text {
                        text: "Настройки приложения"
                        color: "#F6F0FF"
                        font.pixelSize: 22
                        font.bold: true
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 12

                        // Setting 1: Bypass LAN
                        Rectangle {
                            Layout.fillWidth: true
                            height: 60
                            radius: 14
                            color: "#1B1526"
                            border.color: "#40334F"

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16

                                Text {
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    text: "Обход локальной сети (Bypass LAN)"
                                    color: "#F6F0FF"
                                    font.pixelSize: 14
                                    font.bold: true
                                }
                                Switch {
                                    checked: backend.bypassLan
                                    onCheckedChanged: backend.bypassLan = checked
                                }
                            }
                        }

                        // Setting 2: Bypass RU
                        Rectangle {
                            Layout.fillWidth: true
                            height: 60
                            radius: 14
                            color: "#1B1526"
                            border.color: "#40334F"

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16

                                Text {
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    text: "Обход российских ресурсов (.ru / .рф)"
                                    color: "#F6F0FF"
                                    font.pixelSize: 14
                                    font.bold: true
                                }
                                Switch {
                                    checked: backend.bypassRu
                                    onCheckedChanged: backend.bypassRu = checked
                                }
                            }
                        }

                        // Setting 3: Kill Switch
                        Rectangle {
                            Layout.fillWidth: true
                            height: 60
                            radius: 14
                            color: "#1B1526"
                            border.color: "#40334F"

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16

                                Text {
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    text: "Kill Switch (Блокировать трафик без VPN)"
                                    color: "#F6F0FF"
                                    font.pixelSize: 14
                                    font.bold: true
                                }
                                Switch {
                                    checked: backend.killSwitch
                                    onCheckedChanged: backend.killSwitch = checked
                                }
                            }
                        }

                        // Setting 4: Auto Connect
                        Rectangle {
                            Layout.fillWidth: true
                            height: 60
                            radius: 14
                            color: "#1B1526"
                            border.color: "#40334F"

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16

                                Text {
                                    Layout.fillWidth: true
                                    wrapMode: Text.Wrap
                                    text: "Автоподключение при старте"
                                    color: "#F6F0FF"
                                    font.pixelSize: 14
                                    font.bold: true
                                }
                                Switch {
                                    checked: backend.autoConnect
                                    onCheckedChanged: backend.autoConnect = checked
                                }
                            }
                        }

                        // Setting 5: DNS Provider
                        Rectangle {
                            Layout.fillWidth: true
                            height: 60
                            radius: 14
                            color: "#1B1526"
                            border.color: "#40334F"

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16

                                Text {
                                    text: "DNS Сервер:"
                                    color: "#F6F0FF"
                                    font.pixelSize: 14
                                    font.bold: true
                                }
                                Item { Layout.fillWidth: true }
                                ComboBox {
                                    id: dnsCombo
                                    Layout.fillWidth: true
                                    Layout.maximumWidth: 220
                                    Layout.minimumWidth: 0
                                    implicitWidth: 220
                                    implicitHeight: 38
                                    model: ["AdGuard (Семейный)", "Cloudflare (1.1.1.1)", "Google (8.8.8.8)", "Системный"]
                                    currentIndex: model.indexOf(backend.dnsProvider) >= 0 ? model.indexOf(backend.dnsProvider) : 0
                                    onActivated: backend.dnsProvider = currentText

                                    contentItem: Text {
                                        text: dnsCombo.displayText
                                        color: "#F6F0FF"
                                        font.pixelSize: 13
                                        font.bold: true
                                        verticalAlignment: Text.AlignVCenter
                                        leftPadding: 10
                                        elide: Text.ElideRight
                                    }

                                    background: Rectangle {
                                        color: "#2B2239"
                                        radius: 10
                                        border.color: dnsCombo.activeFocus ? "#D0B5FF" : "#40334F"
                                        border.width: 1
                                    }
                                }
                            }
                        }

                        // Setting 6: Open Logs Button / Card
                        Rectangle {
                            Layout.fillWidth: true
                            height: 60
                            radius: 14
                            color: "#2B2239"
                            border.color: "#7041A4"
                            border.width: 1

                            MouseArea {
                                anchors.fill: parent
                                hoverEnabled: true
                                onClicked: win.showLogsModal = true
                            }

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16
                                spacing: 12

                                Text {
                                    text: "📜"
                                    font.pixelSize: 18
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    spacing: 2
                                    Text {
                                        Layout.fillWidth: true
                                        wrapMode: Text.Wrap
                                        text: "Логи работы приложения"
                                        color: "#F6F0FF"
                                        font.pixelSize: 14
                                        font.bold: true
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        wrapMode: Text.Wrap
                                        text: "Просмотр диагностических сообщений Xray и ядра"
                                        color: "#C1B6CF"
                                        font.pixelSize: 11
                                    }
                                }

                                Text {
                                    text: "Открыть >"
                                    color: "#D0B5FF"
                                    font.pixelSize: 13
                                    font.bold: true
                                }
                            }
                        }

                        // Setting 7: Check for App Updates
                        Rectangle {
                            Layout.fillWidth: true
                            height: 60
                            radius: 14
                            color: "#1B1526"
                            border.color: backend.hasPendingUpdateBanner ? "#53E5EF" : "#40334F"
                            border.width: 1

                            MouseArea {
                                anchors.fill: parent
                                enabled: !backend.isCheckingUpdate && !backend.isDownloadingUpdate
                                hoverEnabled: true
                                onClicked: {
                                    if (backend.hasPendingUpdateBanner) {
                                        backend.openUpdateDialog()
                                    } else {
                                        backend.checkForUpdates(true)
                                    }
                                }
                            }

                            RowLayout {
                                anchors.fill: parent
                                anchors.leftMargin: 16
                                anchors.rightMargin: 16
                                spacing: 12

                                Text {
                                    text: "🔄"
                                    font.pixelSize: 18
                                }

                                ColumnLayout {
                                    Layout.fillWidth: true
                                    Layout.minimumWidth: 0
                                    spacing: 2
                                    Text {
                                        Layout.fillWidth: true
                                        wrapMode: Text.Wrap
                                        text: "Обновление приложения"
                                        color: "#F6F0FF"
                                        font.pixelSize: 14
                                        font.bold: true
                                    }
                                    Text {
                                        Layout.fillWidth: true
                                        wrapMode: Text.Wrap
                                        text: backend.hasPendingUpdateBanner
                                            ? ("Вышло обновление " + backend.latestAvailableTag + " · Нажмите для установки")
                                            : ("Текущая версия: v" + backend.appVersion + " · Прямая загрузка без VPN")
                                        color: backend.hasPendingUpdateBanner ? "#53E5EF" : "#C1B6CF"
                                        font.pixelSize: 11
                                    }
                                }

                                Text {
                                    text: backend.isCheckingUpdate
                                        ? "Проверка..."
                                        : (backend.hasPendingUpdateBanner ? "Обновить >" : "Проверить >")
                                    color: backend.hasPendingUpdateBanner ? "#53E5EF" : "#D0B5FF"
                                    font.pixelSize: 13
                                    font.bold: true
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // =========================================================================
    // 3. LOGS MODAL DIALOG (Happ 1:1)
    // =========================================================================
    Rectangle {
        anchors.fill: parent
        color: "#B0000000"
        visible: win.showLogsModal

        onVisibleChanged: {
            if (visible) {
                win.activeLogCategory = 0
                logFlickable.autoFollow = true
                Qt.callLater(logFlickable.scrollToBottom)
            }
        }

        MouseArea {
            anchors.fill: parent
            onClicked: win.showLogsModal = false
        }

        Rectangle {
            anchors.centerIn: parent
            width: Math.min(parent.width - 32, 920)
            height: Math.min(parent.height - 40, 600)
            radius: 20
            color: "#1B1526"
            border.color: "#40334F"
            border.width: 1

            MouseArea { anchors.fill: parent }

            ColumnLayout {
                anchors.fill: parent
                anchors.margins: 20
                spacing: 14

                RowLayout {
                    Layout.fillWidth: true

                    ColumnLayout {
                        spacing: 2
                        Text {
                            text: "Логи"
                            color: "#F6F0FF"
                            font.pixelSize: 22
                            font.bold: true
                        }
                        Text {
                            text: "ℹ️ Нажмите Ctrl+R, чтобы создать отчёт"
                            color: "#C1B6CF"
                            font.pixelSize: 12
                        }
                    }

                    Item { Layout.fillWidth: true }

                    Text {
                        text: "✕"
                        color: "#C1B6CF"
                        font.pixelSize: 20
                        font.bold: true
                        MouseArea {
                            anchors.fill: parent
                            onClicked: win.showLogsModal = false
                        }
                    }
                }

                // Category Tabs Row (Perfectly distributed 1:1 across modal width)
                RowLayout {
                    Layout.fillWidth: true
                    spacing: 6

                    Repeater {
                        model: ["Основной лог", "Лог ядра", "Лог туннеля", "Лог подписок", "Лог службы", "Лог пушей"]

                        delegate: Rectangle {
                            Layout.fillWidth: true
                            height: 38
                            radius: 10
                            color: win.activeLogCategory === index ? "#4C2876" : "#2B2239"
                            border.color: win.activeLogCategory === index ? "#D0B5FF" : "#40334F"

                            Text {
                                anchors.centerIn: parent
                                text: modelData
                                color: win.activeLogCategory === index ? "#F6F0FF" : "#C1B6CF"
                                font.pixelSize: 12
                                font.bold: win.activeLogCategory === index
                                elide: Text.ElideRight
                            }

                            MouseArea {
                                anchors.fill: parent
                                onClicked: {
                                    win.activeLogCategory = index
                                    logFlickable.autoFollow = true
                                    Qt.callLater(logFlickable.scrollToBottom)
                                }
                            }
                        }
                    }
                }

                // Console Window (Fills full width and wraps text properly)
                Rectangle {
                    Layout.fillWidth: true
                    Layout.fillHeight: true
                    radius: 14
                    color: "#121018"
                    border.color: "#40334F"
                    border.width: 1

                    Text {
                        anchors.centerIn: parent
                        visible: logArea.text === ""
                        text: "Записей в этом разделе пока нет"
                        color: "#81718F"
                        font.pixelSize: 13
                    }

                    Flickable {
                        id: logFlickable
                        anchors.fill: parent
                        anchors.margins: 12
                        clip: true
                        contentWidth: width
                        contentHeight: logArea.implicitHeight
                        boundsBehavior: Flickable.StopAtBounds

                        property bool autoFollow: true
                        property bool programmaticScroll: false

                        function scrollToBottom() {
                            programmaticScroll = true
                            contentY = Math.max(0, contentHeight - height)
                            programmaticScroll = false
                        }

                        function updateAutoFollow() {
                            if (programmaticScroll) return
                            if (contentHeight <= height) {
                                autoFollow = true
                            } else {
                                autoFollow = (contentY + height) >= (contentHeight - 24)
                            }
                        }

                        onContentYChanged: updateAutoFollow()
                        onMovementEnded: updateAutoFollow()
                        onContentHeightChanged: {
                            if (autoFollow) {
                                scrollToBottom()
                            } else {
                                const maxY = Math.max(0, contentHeight - height)
                                if (contentY > maxY) {
                                    programmaticScroll = true
                                    contentY = maxY
                                    programmaticScroll = false
                                }
                            }
                        }

                        ScrollBar.vertical: ScrollBar {
                            policy: ScrollBar.AsNeeded
                        }

                        TextEdit {
                            id: logArea
                            width: logFlickable.width - 12
                            color: "#DDDDDD"
                            font.family: "Monospace"
                            font.pixelSize: 12
                            readOnly: true
                            selectByMouse: true
                            activeFocusOnPress: false
                            cursorVisible: false
                            wrapMode: TextEdit.Wrap

                            text: {
                                switch(win.activeLogCategory) {
                                    case 0: return backend.mainLog;
                                    case 1: return backend.coreLog;
                                    case 2: return backend.tunnelLog;
                                    case 3: return backend.subLog;
                                    case 4: return backend.serviceLog;
                                    case 5: return backend.pushLog;
                                    default: return backend.mainLog;
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    // =========================================================================
    // 4. TRIAL DIALOG
    // =========================================================================
    Rectangle {
        anchors.fill: parent
        color: "#B0000000"
        visible: win.showTrialDialog

        MouseArea { anchors.fill: parent }

        Rectangle {
            anchors.centerIn: parent
            width: Math.min(parent.width - 40, 440)
            implicitHeight: trialCol.implicitHeight + 40
            radius: 20
            color: "#1B1526"
            border.color: "#7041A4"
            border.width: 1

            ColumnLayout {
                id: trialCol
                anchors.fill: parent
                anchors.margins: 20
                spacing: 16

                Text {
                    text: "🎁 Бесплатный период на 7 дней!"
                    color: "#F6F0FF"
                    font.pixelSize: 18
                    font.bold: true
                }

                Text {
                    text: "Вам доступен бесплатный пробный период подписки на 7 дней. Желаете активировать его прямо сейчас?"
                    color: "#C1B6CF"
                    font.pixelSize: 13
                    wrapMode: Text.WordWrap
                    Layout.fillWidth: true
                }

                Button {
                    Layout.fillWidth: true
                    height: 44
                    contentItem: Text {
                        text: "Активировать 7 дней бесплатно"
                        color: "#301451"
                        font.bold: true
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                    background: Rectangle { color: "#D0B5FF"; radius: 12 }
                    onClicked: {
                        win.showTrialDialog = false
                        backend.claimTrial()
                    }
                }

                Button {
                    Layout.fillWidth: true
                    height: 40
                    contentItem: Text {
                        text: "Перейти к оплате"
                        color: "#F6F0FF"
                        font.bold: true
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }
                    background: Rectangle { color: "#2B2239"; radius: 12; border.color: "#40334F" }
                    onClicked: {
                        win.showTrialDialog = false
                        win.showPaymentModal = true
                    }
                }
            }
        }
    }

    // =========================================================================
    // 5. PAYMENT MODAL DIALOG
    // =========================================================================
    Rectangle {
        anchors.fill: parent
        color: "#B0000000"
        visible: win.showPaymentModal

        MouseArea {
            anchors.fill: parent
            onClicked: {
                if (!backend.isPaymentLoading) {
                    win.showPaymentModal = false
                }
            }
        }

        Rectangle {
            anchors.centerIn: parent
            width: Math.min(parent.width - 40, 500)
            implicitHeight: payCol.implicitHeight + 40
            radius: 20
            color: "#1B1526"
            border.color: "#40334F"
            border.width: 1

            MouseArea { anchors.fill: parent }

            ColumnLayout {
                id: payCol
                anchors.fill: parent
                anchors.margins: 24
                spacing: 16

                RowLayout {
                    Layout.fillWidth: true
                    Text {
                        text: "Оплата подписки Aether"
                        color: "#F6F0FF"
                        font.pixelSize: 18
                        font.bold: true
                    }
                    Item { Layout.fillWidth: true }
                    Text {
                        text: "✕"
                        color: "#C1B6CF"
                        font.pixelSize: 18
                        font.bold: true
                        MouseArea {
                            anchors.fill: parent
                            onClicked: win.showPaymentModal = false
                        }
                    }
                }

                Text {
                    text: "Укажите логин или email для пополнения счета:"
                    color: "#C1B6CF"
                    font.pixelSize: 13
                }

                TextField {
                    id: payUserField
                    Layout.fillWidth: true
                    text: backend.userEmail
                    placeholderText: "Логин (name), sub_id или Email"
                    font.pixelSize: 14
                    color: "#F6F0FF"
                    placeholderTextColor: "#81718F"
                    background: Rectangle {
                        color: "#2B2239"
                        radius: 12
                        border.color: payUserField.activeFocus ? "#D0B5FF" : "#40334F"
                    }
                }

                Text {
                    text: "Выберите тарифный план:"
                    color: "#C1B6CF"
                    font.pixelSize: 13
                }

                ColumnLayout {
                    Layout.fillWidth: true
                    spacing: 8

                    Repeater {
                        model: [
                            { months: 1, title: "1 месяц", price: "150 ₽" },
                            { months: 3, title: "3 месяца", price: "420 ₽ (скидка 30 ₽)" },
                            { months: 6, title: "6 месяцев", price: "800 ₽ (выгодно, 133 ₽/мес)" },
                            { months: 12, title: "12 месяцев", price: "1500 ₽ (максимальная выгода)" }
                        ]

                        delegate: Rectangle {
                            Layout.fillWidth: true
                            height: 52
                            radius: 12
                            color: win.selectedMonths === modelData.months ? "#4C2876" : "#2B2239"
                            border.color: win.selectedMonths === modelData.months ? "#D0B5FF" : "#40334F"
                            border.width: win.selectedMonths === modelData.months ? 2 : 1

                            MouseArea {
                                anchors.fill: parent
                                onClicked: win.selectedMonths = modelData.months
                            }

                            RowLayout {
                                anchors.fill: parent
                                anchors.margins: 14

                                ColumnLayout {
                                    spacing: 2
                                    Text {
                                        text: modelData.title
                                        color: "#F6F0FF"
                                        font.bold: true
                                        font.pixelSize: 14
                                    }
                                    Text {
                                        text: modelData.price
                                        color: "#C1B6CF"
                                        font.pixelSize: 12
                                    }
                                }

                                Item { Layout.fillWidth: true }

                                Rectangle {
                                    width: 18
                                    height: 18
                                    radius: 9
                                    color: win.selectedMonths === modelData.months ? "#D0B5FF" : "transparent"
                                    border.color: "#D0B5FF"
                                    border.width: 2
                                }
                            }
                        }
                    }
                }

                TextField {
                    id: promoCodeField
                    Layout.fillWidth: true
                    placeholderText: "Промокод (если есть)"
                    font.pixelSize: 14
                    color: "#F6F0FF"
                    placeholderTextColor: "#81718F"
                    background: Rectangle {
                        color: "#2B2239"
                        radius: 12
                        border.color: promoCodeField.activeFocus ? "#D0B5FF" : "#40334F"
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    height: 38
                    radius: 10
                    color: "#2B2239"

                    RowLayout {
                        anchors.centerIn: parent
                        spacing: 8
                        Text { text: "ℹ️"; font.pixelSize: 14 }
                        Text {
                            text: "Оплата по СБП (Без VPN, в 1 клик через банк)"
                            color: "#C1B6CF"
                            font.pixelSize: 12
                        }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    height: 36
                    radius: 10
                    color: "#421820"
                    border.color: "#FF4757"
                    visible: win.paymentErrorMessage !== ""

                    Text {
                        anchors.centerIn: parent
                        text: win.paymentErrorMessage
                        color: "#FF4757"
                        font.pixelSize: 12
                    }
                }

                Button {
                    Layout.fillWidth: true
                    height: 48
                    enabled: !backend.isPaymentLoading

                    contentItem: Text {
                        text: backend.isPaymentLoading ? "Создание счета..." : "Перейти к оплате СБП"
                        color: "#301451"
                        font.bold: true
                        font.pixelSize: 15
                        horizontalAlignment: Text.AlignHCenter
                        verticalAlignment: Text.AlignVCenter
                    }

                    background: Rectangle {
                        color: "#D0B5FF"
                        radius: 12
                    }

                    onClicked: {
                        win.paymentErrorMessage = ""
                        backend.createPaymentUrl(win.selectedMonths, promoCodeField.text, payUserField.text)
                    }
                }
            }
        }
    }

    // =========================================================================
    // 6. SUPPORT CLEAR CHAT CONFIRMATION DIALOG
    // =========================================================================
    Rectangle {
        anchors.fill: parent
        color: "#B0000000"
        visible: win.showSupportClearDialog && backend.isLoggedIn

        MouseArea {
            anchors.fill: parent
            onClicked: win.showSupportClearDialog = false
        }

        Rectangle {
            anchors.centerIn: parent
            width: Math.min(parent.width - 40, 400)
            implicitHeight: clearChatCol.implicitHeight + 44
            radius: 24
            color: "#1B1526"
            border.color: "#40334F"
            border.width: 1

            MouseArea { anchors.fill: parent }

            ColumnLayout {
                id: clearChatCol
                anchors.fill: parent
                anchors.margins: 22
                spacing: 16

                Rectangle {
                    Layout.alignment: Qt.AlignHCenter
                    width: 48
                    height: 48
                    radius: 24
                    color: "#421820"
                    border.color: "#FF4757"
                    border.width: 1

                    Text {
                        anchors.centerIn: parent
                        text: "🗑️"
                        font.pixelSize: 20
                    }
                }

                Text {
                    Layout.fillWidth: true
                    text: "Очистка чата"
                    color: "#F6F0FF"
                    font.pixelSize: 18
                    font.bold: true
                    horizontalAlignment: Text.AlignHCenter
                }

                Text {
                    Layout.fillWidth: true
                    text: "Чат будет очищен в приложении, вы уверены?"
                    color: "#C1B6CF"
                    font.pixelSize: 14
                    wrapMode: Text.WordWrap
                    horizontalAlignment: Text.AlignHCenter
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12

                    Button {
                        Layout.fillWidth: true
                        height: 42
                        contentItem: Text {
                            text: "Нет"
                            color: "#F6F0FF"
                            font.bold: true
                            font.pixelSize: 14
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                        background: Rectangle {
                            color: "#2B2239"
                            radius: 12
                            border.color: "#40334F"
                            border.width: 1
                        }
                        onClicked: win.showSupportClearDialog = false
                    }

                    Button {
                        Layout.fillWidth: true
                        height: 42
                        contentItem: Text {
                            text: "Да"
                            color: "#FFFFFF"
                            font.bold: true
                            font.pixelSize: 14
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                        background: Rectangle {
                            color: "#FF4757"
                            radius: 12
                        }
                        onClicked: {
                            win.showSupportClearDialog = false
                            backend.clearSupportChatLocal()
                        }
                    }
                }
            }
        }
    }

    // =========================================================================
    // 7. APP UPDATE MODAL DIALOG
    // =========================================================================
    Rectangle {
        anchors.fill: parent
        color: "#B0000000"
        visible: backend.hasAvailableUpdate

        MouseArea {
            anchors.fill: parent
            onClicked: {
                if (!backend.isDownloadingUpdate) backend.dismissUpdate()
            }
        }

        Rectangle {
            anchors.centerIn: parent
            width: Math.min(parent.width - 40, 440)
            implicitHeight: updateModalCol.implicitHeight + 44
            radius: 24
            color: "#1B1526"
            border.color: "#7041A4"
            border.width: 1

            MouseArea { anchors.fill: parent }

            ColumnLayout {
                id: updateModalCol
                anchors.fill: parent
                anchors.margins: 22
                spacing: 14

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 10

                    Rectangle {
                        width: 40
                        height: 40
                        radius: 20
                        color: "#33224C"
                        border.color: "#7041A4"
                        border.width: 1

                        Text {
                            anchors.centerIn: parent
                            text: "🚀"
                            font.pixelSize: 18
                        }
                    }

                    ColumnLayout {
                        Layout.fillWidth: true
                        spacing: 2

                        Text {
                            Layout.fillWidth: true
                            text: "Доступно обновление (" + backend.updateTagName + ")"
                            color: "#F6F0FF"
                            font.pixelSize: 17
                            font.bold: true
                            wrapMode: Text.WordWrap
                        }

                        Text {
                            Layout.fillWidth: true
                            text: "Текущая версия: v" + backend.appVersion
                            color: "#C1B6CF"
                            font.pixelSize: 12
                        }
                    }
                }

                Text {
                    Layout.fillWidth: true
                    text: "Найдена новая версия Aether VPN. Хотите скачать и обновить приложение прямо сейчас?"
                    color: "#C1B6CF"
                    font.pixelSize: 13
                    wrapMode: Text.WordWrap
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: updateProgressCol.implicitHeight + 20
                    radius: 12
                    color: "#2B2239"
                    border.color: "#40334F"
                    visible: backend.isDownloadingUpdate

                    ColumnLayout {
                        id: updateProgressCol
                        anchors.fill: parent
                        anchors.margins: 10
                        spacing: 8

                        ProgressBar {
                            Layout.fillWidth: true
                            indeterminate: backend.updateTotalBytes <= 0
                            from: 0
                            to: 1
                            value: backend.updateTotalBytes > 0 ? Math.min(1, Math.max(0, backend.updateDownloadedBytes / backend.updateTotalBytes)) : 0
                        }

                        Text {
                            Layout.fillWidth: true
                            text: {
                                if (backend.updateTotalBytes > 0) {
                                    var pct = Math.round((backend.updateDownloadedBytes / backend.updateTotalBytes) * 100);
                                    var dlMb = (backend.updateDownloadedBytes / (1024 * 1024)).toFixed(1);
                                    var totMb = (backend.updateTotalBytes / (1024 * 1024)).toFixed(1);
                                    return pct + "% · " + dlMb + " МБ из " + totMb + " МБ";
                                }
                                if (backend.updateDownloadedBytes > 0 && backend.updateStatusText === "Скачивание обновления...") {
                                    var mb = (backend.updateDownloadedBytes / (1024 * 1024)).toFixed(1);
                                    return "Загрузка: " + mb + " МБ...";
                                }
                                return backend.updateStatusText !== "" ? backend.updateStatusText : "Подготовка обновления...";
                            }
                            color: "#D0B5FF"
                            font.pixelSize: 12
                            font.bold: true
                        }
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: updateErrText.implicitHeight + 16
                    radius: 10
                    color: "#421820"
                    border.color: "#FF4757"
                    visible: backend.updateDownloadError !== ""

                    Text {
                        id: updateErrText
                        anchors.fill: parent
                        anchors.margins: 8
                        text: backend.updateDownloadError
                        color: "#FF4757"
                        font.pixelSize: 12
                        wrapMode: Text.WordWrap
                    }
                }

                Rectangle {
                    Layout.fillWidth: true
                    implicitHeight: Math.min(updateNotesText.implicitHeight + 20, 160)
                    radius: 12
                    color: "#140F1E"
                    border.color: "#40334F"
                    visible: backend.updateReleaseNotes !== ""

                    Flickable {
                        anchors.fill: parent
                        anchors.margins: 10
                        clip: true
                        contentWidth: width
                        contentHeight: updateNotesText.implicitHeight

                        Text {
                            id: updateNotesText
                            width: parent.width
                            text: backend.updateReleaseNotes
                            color: "#C1B6CF"
                            font.pixelSize: 12
                            wrapMode: Text.WordWrap
                        }
                    }
                }

                RowLayout {
                    Layout.fillWidth: true
                    spacing: 12

                    Button {
                        Layout.fillWidth: true
                        height: 44
                        enabled: !backend.isDownloadingUpdate
                        opacity: enabled ? 1.0 : 0.5
                        contentItem: Text {
                            text: "Позже"
                            color: "#F6F0FF"
                            font.bold: true
                            font.pixelSize: 14
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                        background: Rectangle {
                            color: "#2B2239"
                            radius: 12
                            border.color: "#40334F"
                            border.width: 1
                        }
                        onClicked: backend.dismissUpdate()
                    }

                    Button {
                        Layout.fillWidth: true
                        height: 44
                        enabled: !backend.isDownloadingUpdate
                        opacity: enabled ? 1.0 : 0.7
                        contentItem: Text {
                            text: backend.isDownloadingUpdate ? "Обновление..." : "Скачать и обновить"
                            color: "#301451"
                            font.bold: true
                            font.pixelSize: 14
                            horizontalAlignment: Text.AlignHCenter
                            verticalAlignment: Text.AlignVCenter
                        }
                        background: Rectangle {
                            color: "#D0B5FF"
                            radius: 12
                        }
                        onClicked: backend.downloadAndInstallUpdate()
                    }
                }
            }
        }
    }

    // Toast Popup Notification
    Rectangle {
        id: toast
        anchors.bottom: parent.bottom
        anchors.bottomMargin: 24
        anchors.horizontalCenter: parent.horizontalCenter
        height: 40
        width: toastText.implicitWidth + 32
        radius: 20
        color: "#2B2239"
        border.color: "#40334F"
        visible: opacity > 0
        opacity: 0

        Behavior on opacity { NumberAnimation { duration: 250 } }

        Text {
            id: toastText
            anchors.centerIn: parent
            color: "#F6F0FF"
            font.pixelSize: 13
        }

        Timer {
            id: toastTimer
            interval: 2500
            onTriggered: toast.opacity = 0
        }

        function show(msg) {
            toastText.text = msg
            toast.opacity = 1
            toastTimer.restart()
        }
    }
}
