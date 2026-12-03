use std::sync::LazyLock;

static ENGLISH: LazyLock<bool> = LazyLock::new(|| {
    std::env::var("AETHER_LANG").is_ok_and(|locale| {
        let language = locale.split(['_', '-', '.']).next().unwrap_or_default();
        language.eq_ignore_ascii_case("en")
    })
});

pub fn tr(text: &str) -> &str {
    if !*ENGLISH { return text; }
    match text {
        "Аккаунт" => "Account", "Аккаунт и подписка" => "Account and subscription",
        "Настройки" => "Settings", "Логи" => "Logs", "Новости" => "News", "Поддержка" => "Support",
        "Обновления" => "Updates", "Выход" => "Quit", "Свернуть в трей" => "Hide to tray",
        "Серверы подписки" => "Subscription servers", "Обновить список" => "Refresh servers",
        "Сведения об узле" => "Server details", "Скопировать лог" => "Copy log",
        "Лог скопирован" => "Log copied",
        "Подключить" => "Connect", "Отключить" => "Disconnect", "Подключение…" => "Connecting…",
        "Готовы к подключению" => "Ready to connect", "Сетевая защита отключена" => "Network protection is off",
        "Сетевая защита включена" => "Network protection is on", "Туннель Aether активен" => "Aether tunnel active",
        "Туннелем управляет другой экземпляр" => "Another instance controls the tunnel",
        "Ошибка подключения" => "Connection error", "Загрузка" => "Download", "Отдача" => "Upload",
        "Ожидание ответа от Сетевой защиты" => "Waiting for a response from Network Protection",
        "Локальная сеть без VPN" => "Bypass VPN for the local network",
        "Российские ресурсы напрямую" => "Bypass VPN for Russian sites",
        "Подключаться при запуске" => "Connect on startup",
        "Группировать серверы по странам" => "Group servers by country",
        "Маршруты применятся при следующем подключении." => "Routes apply on the next connection.",
        "Сохранить" => "Save", "Войти" => "Sign in", "Выйти из аккаунта" => "Sign out",
        "Вход" => "Sign in", "Регистрация" => "Register", "Привязать подписку" => "Link subscription",
        "Привязать" => "Link", "Зарегистрироваться" => "Register", "Подтвердить код" => "Confirm code",
        "Логин или email" => "Username or email", "Логин" => "Username", "Пароль" => "Password",
        "Повтори пароль" => "Repeat password", "Ключ подписки" => "Subscription key", "Код из письма" => "Email code",
        "Проверить доступность триала" => "Check trial availability",
        "Активировать триал на 7 дней" => "Activate the 7-day trial", "Продлить подписку" => "Renew subscription",
        "Промокод (необязательно)" => "Promo code (optional)", "Логин или email получателя" => "Recipient username or email",
        "Получить ссылку оплаты" => "Get payment link", "Открыть страницу оплаты" => "Open payment page",
        "Обновить" => "Refresh", "Очистить историю" => "Clear history", "Отметить прочитанным" => "Mark as read",
        "Сообщение в поддержку" => "Message support", "Отправить" => "Send",
        "Проверить обновления" => "Check for updates", "Скачать и обновить" => "Download and update",
        "Нажмите «Скачать и обновить», чтобы установить её поверх текущей." => "Click “Download and update” to install it over the current version.",
        "Отменить скачивание" => "Cancel download", "Установлена последняя версия" => "Aether is up to date",
        "Доступно новое обновление" => "New update available",
        "Основной" => "General", "Ядро" => "Core", "Туннель" => "Tunnel",
        "Осталось дней" => "Days remaining", "Подписки" => "Subscriptions", "Службы" => "Services", "Уведомления" => "Notifications",
        "Распаковка обновления…" => "Extracting update…",
        "Подтверждение установки…" => "Confirm installation…", "Сборка обновления…" => "Building update…",
        "Узел" => "Server", "Адрес" => "Address", "Протокол" => "Protocol",
        "Время подключения" => "Connection time", "Пока нет записей" => "No entries yet",
        "1 месяц" => "1 month", "3 месяца" => "3 months", "6 месяцев" => "6 months", "12 месяцев" => "12 months",
        "Запрос к серверу…" => "Contacting the server…", "Проверка обновлений…" => "Checking for updates…",
        "Скачивание обновления…" => "Downloading the update…",
        "Скачивание отменено" => "Download canceled", "Загрузка подписки…" => "Loading subscription…",
        "Отключи VPN, чтобы обновить список узлов" => "Disconnect the VPN to refresh the server list",
        "Сообщение отправлено" => "Message sent", "Введи сообщение" => "Enter a message",
        "Триал доступен" => "Trial available", "Триал недоступен" => "Trial unavailable",
        "Триал на 7 дней активирован" => "7-day trial activated",
        "Код подтверждения отправлен на email" => "Verification code sent by email",
        "Срок подписки пока неизвестен" => "Subscription expiration is unknown",
        "Обновление установлено. Открой Aether из меню." => "Update installed. Open Aether from the app menu.",
        "Успешный вход в аккаунт" => "Signed in successfully",
        "Вы вышли из аккаунта" => "You signed out",
        "Список серверов обновился" => "Server list updated",
        "Проверить пинг" => "Check ping",
        "Задержка HTTPS через сервер" => "HTTPS latency through the server",
        "Нет ответа через сервер" => "No response through the server",
        "мс" => "ms",
        "Открыть страницу релиза" => "Open release page",
        _ => text,
    }
}
