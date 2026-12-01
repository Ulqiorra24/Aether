use crate::locale::tr;
use aether_core::{account, http::Request, settings};
use base64::{engine::general_purpose::STANDARD, Engine};
use gtk::{glib, prelude::*};
use serde_json::{json, Value};
use std::{cell::{Cell, RefCell}, rc::Rc, time::Duration};
use url::Url;

use crate::data::{save_settings, settings_path, Session};

type Changed = Rc<dyn Fn()>;

pub fn page(changed: Changed) -> gtk::Box {
    let layout = crate::page_box();
    layout.append(&crate::left_label(tr("Ваш профиль и тариф"), "status"));
    let form = gtk::Box::new(gtk::Orientation::Vertical, 12);
    form.set_margin_top(20);
    form.set_margin_bottom(20);
    form.set_margin_start(20);
    form.set_margin_end(20);
    form.add_css_class("card");
    form.set_valign(gtk::Align::Center);
    let center = gtk::Box::new(gtk::Orientation::Vertical, 0);
    center.set_vexpand(true);
    center.set_valign(gtk::Align::Center);
    center.append(&form);
    layout.append(&center);

    let feedback = gtk::Label::new(None);
    feedback.add_css_class("muted");
    feedback.set_wrap(true);
    feedback.set_xalign(0.0);

    match Session::load() {
        Ok(session) if session.account.is_some() => signed_in(&form, &feedback, session, changed),
        Ok(_) => feedback.set_text(tr("Войди в аккаунт")),
        Err(error) => feedback.set_text(&error),
    }
    form.append(&feedback);
    layout
}

pub fn auth_page(changed: Changed) -> gtk::ScrolledWindow {
    let scroll = gtk::ScrolledWindow::builder()
        .hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    scroll.add_css_class("auth-page");
    let center = gtk::Box::new(gtk::Orientation::Vertical, 12);
    center.set_halign(gtk::Align::Center);
    center.set_valign(gtk::Align::Center);
    center.set_margin_top(24);
    center.set_margin_bottom(24);
    center.set_margin_start(18);
    center.set_margin_end(18);
    scroll.set_child(Some(&center));

    let badge = gtk::Overlay::new();
    badge.add_css_class("auth-logo");
    badge.set_size_request(76, 76);
    badge.set_halign(gtk::Align::Center);
    badge.set_valign(gtk::Align::Center);
    badge.add_overlay(&crate::brand_icon(34));
    center.append(&badge);
    center.append(&crate::label("Aether", "auth-title"));
    center.append(&crate::label(tr("Личный кабинет VPN"), "muted"));

    let form = gtk::Box::new(gtk::Orientation::Vertical, 12);
    form.set_width_request(480);
    form.set_halign(gtk::Align::Center);
    form.set_valign(gtk::Align::Center);
    form.add_css_class("auth-card");
    center.append(&form);
    let feedback = crate::left_label("", "muted");
    feedback.set_wrap(true);
    guest(&form, &feedback, changed);
    form.append(&feedback);
    scroll
}

fn auth_field(title: &str, input: &impl IsA<gtk::Widget>) -> gtk::Box {
    let field = gtk::Box::new(gtk::Orientation::Vertical, 4);
    field.append(&crate::left_label(tr(title), "auth-field-label"));
    input.add_css_class("auth-input");
    field.append(input);
    field
}

fn guest(form: &gtk::Box, feedback: &gtk::Label, changed: Changed) {
    let mode = Rc::new(Cell::new(0));
    let tabs = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    tabs.set_homogeneous(true);
    let buttons = ["Вход", "Регистрация", "С подпиской"].map(|title| {
        let button = gtk::ToggleButton::with_label(tr(title));
        button.add_css_class("control");
        button.add_css_class("auth-tab");
        tabs.append(&button);
        button
    });
    for button in &buttons[1..] { button.set_group(Some(&buttons[0])); }
    buttons[0].set_active(true);
    let login = gtk::Entry::builder().placeholder_text(tr("Логин или email")).build();
    let email = gtk::Entry::builder().placeholder_text("Email").build();
    let password = gtk::PasswordEntry::builder().placeholder_text(tr("Пароль")).show_peek_icon(true).build();
    let repeat = gtk::PasswordEntry::builder().placeholder_text(tr("Повтори пароль")).build();
    let key = gtk::PasswordEntry::builder().placeholder_text(tr("Ключ подписки")).build();
    let code = gtk::Entry::builder().placeholder_text(tr("Код из письма")).build();
    let submit = gtk::Button::with_label(tr("Войти"));
    submit.add_css_class("connect");
    let login_row = auth_field("Логин или Email", &login);
    let email_row = auth_field("Email", &email);
    let password_row = auth_field("Пароль", &password);
    let repeat_row = auth_field("Повторите пароль", &repeat);
    let key_row = auth_field("Ключ подписки / Sub ID", &key);
    let code_row = auth_field("Код подтверждения", &code);
    form.append(&tabs);
    for row in [&login_row, &email_row, &password_row, &repeat_row, &key_row, &code_row] {
        form.append(row);
    }
    form.append(&submit);
    let recovery = gtk::Button::with_label(tr("Восстановить пароль"));
    recovery.add_css_class("control");
    form.append(&recovery);
    recovery.connect_clicked(glib::clone!(#[weak] login, #[weak] password, #[weak] feedback, move |button| {
        if let Some(parent) = button.root().and_downcast::<gtk::Window>() {
            show_recovery(&parent, &login, &password, &feedback);
        }
    }));

    for row in [&email_row, &repeat_row, &key_row, &code_row] { row.set_visible(false); }
    for field in [&login, &email, &code] {
        let submit = submit.downgrade();
        field.connect_activate(move |_| {
            if let Some(submit) = submit.upgrade().filter(|button| button.is_sensitive()) {
                submit.emit_clicked();
            }
        });
    }
    let challenge = Rc::new(RefCell::new(None::<(String, String)>));
    for (selected, tab) in buttons.iter().enumerate() {
        let (mode, challenge, feedback, submit) =
            (mode.clone(), challenge.clone(), feedback.clone(), submit.clone());
        let (login, password, repeat, key) = (login.clone(), password.clone(), repeat.clone(), key.clone());
        let (login_row, email_row, password_row, repeat_row, key_row, code_row) =
            (login_row.clone(), email_row.clone(), password_row.clone(), repeat_row.clone(), key_row.clone(), code_row.clone());
        let recovery = recovery.clone();
        tab.connect_toggled(move |button| {
            if !button.is_active() { return; }
            mode.set(selected);
            recovery.set_visible(selected == 0);
            challenge.borrow_mut().take();
            code_row.set_visible(false);
            login_row.set_visible(true);
            login.set_placeholder_text(Some(tr(if selected == 1 { "Придумайте логин" } else { "Ваш логин или email" })));
            if let Some(title) = login_row.first_child().and_then(|widget| widget.downcast::<gtk::Label>().ok()) {
                title.set_text(tr(if selected == 1 { "Логин" } else { "Логин или Email" }));
            }
            email_row.set_visible(selected == 1);
            repeat_row.set_visible(selected == 1);
            key_row.set_visible(selected == 2);
            password_row.set_visible(true);
            password.set_text("");
            repeat.set_text("");
            key.set_text("");
            submit.set_label(tr(match selected { 1 => "Зарегистрироваться", 2 => "Активировать подписку", _ => "Войти" }));
            feedback.set_text("");
        });
    }

    for field in [&password, &repeat, &key] {
        let submit = submit.downgrade();
        field.connect_activate(move |_| {
            if let Some(submit) = submit.upgrade().filter(|button| button.is_sensitive()) {
                submit.emit_clicked();
            }
        });
    }
    submit.connect_clicked({
        let form = form.downgrade();
        let feedback = feedback.clone();
        move |submit| {
            let submit = submit.downgrade();
            let Some(form) = form.upgrade() else { return; };
            let pending = challenge.borrow().clone();
            let (action, input, fallback) = if let Some((id, fallback)) = pending {
                ("confirm", json!({"challenge": id, "code": code.text().as_str()}), fallback)
            } else {
                let selected = mode.get();
                let action = match selected { 1 => "register", 2 => "link", _ => "login" };
                if selected == 1 && repeat.text().is_empty() {
                    feedback.set_text(tr("Повтори пароль"));
                    return;
                }
                let fallback = login.text();
                (action, json!({
                    "account": login.text().as_str(), "email": email.text().as_str(),
                    "password": password.text().as_str(), "confirmation": repeat.text().as_str(),
                    "subId": key.text().as_str(),
                }), fallback.to_string())
            };
            let (challenge, code, password, repeat, key) =
                (challenge.clone(), code.clone(), password.clone(), repeat.clone(), key.clone());
            let (changed, feedback) = (changed.clone(), feedback.clone());
            let (login_row, email_row, password_row, repeat_row, key_row, code_row) =
                (login_row.clone(), email_row.clone(), password_row.clone(), repeat_row.clone(), key_row.clone(), code_row.clone());
            finish_request(&form, &feedback.clone(), action, input, fallback.clone(), move |result| {
                if let Some(id) = result["challenge"].as_str() {
                    if id.is_empty() { return Err("Сервер не вернул идентификатор подтверждения".into()); }
                    *challenge.borrow_mut() = Some((id.to_owned(), fallback.clone()));
                    for row in [&login_row, &email_row, &password_row, &repeat_row, &key_row] {
                        row.set_visible(false);
                    }
                    for item in [&password, &repeat, &key] { item.set_text(""); }
                    if let Some(submit) = submit.upgrade() { submit.set_label(tr("Подтвердить код")); }
                    code_row.set_visible(true);
                    code.grab_focus();
                    feedback.set_text(tr("Код подтверждения отправлен на email"));
                    return Ok(());
                }
                save_settings(session_changes(&result)?)?;
                crate::logs::write("AUTH", "Вход в аккаунт подтверждён");
                changed();
                Ok(())
            });
        }
    });

}

fn show_recovery(parent: &gtk::Window, login: &gtk::Entry, login_password: &gtk::PasswordEntry, login_feedback: &gtk::Label) {
    let dialog = gtk::Window::builder().title(tr("Восстановление пароля"))
        .transient_for(parent).modal(true).destroy_with_parent(true)
        .default_width(384).resizable(false).build();
    dialog.add_css_class("aether");
    let form = gtk::Box::new(gtk::Orientation::Vertical, 10);
    form.set_margin_top(16);
    form.set_margin_bottom(16);
    form.set_margin_start(18);
    form.set_margin_end(18);
    dialog.set_child(Some(&form));

    let email = gtk::Entry::builder().placeholder_text("Email").build();
    if login.text().contains('@') { email.set_text(&login.text()); }
    let code = gtk::Entry::builder().max_length(6).input_purpose(gtk::InputPurpose::Digits).build();
    let password = gtk::PasswordEntry::builder().show_peek_icon(true).build();
    let repeat = gtk::PasswordEntry::builder().show_peek_icon(true).build();
    let email_row = auth_field("Email", &email);
    let code_row = auth_field("Код из письма", &code);
    let password_row = auth_field("Новый пароль", &password);
    let repeat_row = auth_field("Повторите пароль", &repeat);
    for row in [&email_row, &code_row, &password_row, &repeat_row] { form.append(row); }
    for row in [&code_row, &password_row, &repeat_row] { row.hide(); }
    let submit = gtk::Button::with_label(tr("Отправить код"));
    submit.add_css_class("connect");
    form.append(&submit);
    let restart = gtk::Button::with_label(tr("Запросить новый код"));
    restart.add_css_class("control");
    restart.hide();
    form.append(&restart);
    let feedback = crate::left_label("", "muted");
    feedback.set_wrap(true);
    feedback.set_max_width_chars(42);
    form.append(&feedback);
    let challenge = Rc::new(RefCell::new(String::new()));
    restart.connect_clicked(glib::clone!(
        #[strong] challenge, #[weak] email_row, #[weak] code_row, #[weak] password_row,
        #[weak] repeat_row, #[weak] email, #[weak] code, #[weak] password, #[weak] repeat,
        #[weak] submit, #[weak] feedback, move |button| {
            challenge.borrow_mut().clear();
            for row in [&code_row, &password_row, &repeat_row] { row.hide(); }
            code.set_text("");
            password.set_text("");
            repeat.set_text("");
            feedback.set_text("");
            email_row.show();
            email.grab_focus();
            submit.set_label(tr("Отправить код"));
            button.hide();
        }
    ));
    submit.connect_clicked(glib::clone!(
        #[strong] challenge, #[weak] dialog, #[weak] form, #[weak] feedback,
        #[weak] email, #[weak] code, #[weak] password, #[weak] repeat,
        #[weak] email_row, #[weak] code_row, #[weak] password_row, #[weak] repeat_row,
        #[weak] restart, #[weak] login, #[weak] login_password, #[weak] login_feedback,
        move |submit| {
            let action = if challenge.borrow().is_empty() { "reset_start" }
                else if password_row.is_visible() { "reset_finish" } else { "reset_verify" };
            let input = json!({"email": email.text().as_str(), "challenge": challenge.borrow().as_str(),
                "code": code.text().as_str(), "password": password.text().as_str(),
                "confirmation": repeat.text().as_str()});
            let submit = submit.clone();
            let challenge = challenge.clone();
            finish_request(&form, &feedback.clone(), action, input, String::new(), move |result| {
                match action {
                    "reset_start" => {
                        *challenge.borrow_mut() = result["challenge"].as_str().ok_or("Сервер не вернул идентификатор запроса")?.to_owned();
                        email_row.hide();
                        code_row.show();
                        restart.show();
                        code.grab_focus();
                        submit.set_label(tr("Проверить код"));
                        feedback.set_text(tr("Если email привязан к аккаунту, на него придёт код."));
                    }
                    "reset_verify" => {
                        code_row.hide();
                        password_row.show();
                        repeat_row.show();
                        password.grab_focus();
                        submit.set_label(tr("Подтвердить"));
                    }
                    _ => {
                        login.set_text(email.text().trim());
                        login_password.set_text("");
                        login_feedback.set_text(tr("Пароль изменён. Войдите с новым паролем."));
                        login_password.grab_focus();
                        dialog.close();
                    }
                }
                Ok(())
            });
        }
    ));
    dialog.present();
    email.grab_focus();
}

fn signed_in(form: &gtk::Box, feedback: &gtk::Label, session: Session, changed: Changed) {
    let name = session.account.unwrap_or_default();
    let heading = gtk::Label::new(Some(&format!("Пользователь: {name}")));
    heading.add_css_class("heading");
    heading.set_xalign(0.0);
    heading.set_wrap(true);
    form.append(&heading);
    let days = gtk::Label::new(None);
    days.add_css_class("subscription-status");
    days.set_xalign(0.0);
    crate::data::watch_subscription_days(&days, show_days);
    form.append(&days);

    let renew = gtk::Button::with_label(tr("Продлить/Купить подписку"));
    renew.add_css_class("connect");
    renew.set_hexpand(true);
    renew.connect_clicked({
        let name = name.clone();
        let days = days.downgrade();
        move |button| {
            if let Some(parent) = button.root().and_then(|root| root.downcast::<gtk::Window>().ok()) {
                open_renewal(&parent, button, &name, days.clone());
            }
        }
    });
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    actions.append(&renew);
    let logout = gtk::Button::with_label(tr("Выйти из аккаунта"));
    logout.add_css_class("control");
    logout.connect_clicked({
        let feedback = feedback.clone();
        move |_| match settings_path().and_then(|path| settings::apply("logout", &json!({"path": path}))) {
            Ok(_) => {
                crate::logs::write("AUTH", "Выход из аккаунта");
                changed();
            }
            Err(error) => feedback.set_text(&error),
        }
    });
    actions.append(&logout);
    form.append(&actions);
}

const TARIFFS: [(u32, &str, &str); 4] = [
    (1, "1 месяц", "150 ₽"),
    (3, "3 месяца", "420 ₽ (скидка 30 ₽)"),
    (6, "6 месяцев", "800 ₽ (выгодно, 133 ₽/мес)"),
    (12, "12 месяцев", "1500 ₽ (максимальная выгода)"),
];

fn show_payment(parent: &gtk::Window, account_name: &str) {
    let dialog = gtk::Window::builder().title(tr("Оплата подписки Aether"))
        .transient_for(parent).modal(true).destroy_with_parent(true).default_width(480).build();
    if let Some(app) = parent.application() { dialog.set_application(Some(&app)); }
    dialog.add_css_class("aether");
    let form = crate::page_box();
    dialog.set_child(Some(&form));

    form.append(&crate::left_label(tr("Укажите логин или email для пополнения счёта"), "muted"));
    let recipient = gtk::Entry::builder().placeholder_text(tr("Логин, sub_id или email")).text(account_name).build();
    form.append(&recipient);
    form.append(&crate::left_label(tr("Выберите тарифный план"), "muted"));

    let plans = gtk::Box::new(gtk::Orientation::Vertical, 8);
    let selected = Rc::new(std::cell::Cell::new(1));
    let mut group = None;
    for (months, title, price) in TARIFFS {
        let button = gtk::ToggleButton::new();
        button.add_css_class("control");
        if let Some(first) = &group { button.set_group(Some(first)); }
        else { group = Some(button.clone()); }
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        let text = gtk::Box::new(gtk::Orientation::Vertical, 3);
        text.set_hexpand(true);
        text.append(&crate::left_label(tr(title), "heading"));
        text.append(&crate::left_label(price, "muted"));
        row.append(&text);
        row.append(&crate::label("◯", "server-radio"));
        button.set_child(Some(&row));
        button.set_active(months == 1);
        let selected = selected.clone();
        button.connect_toggled(move |button| {
            if button.is_active() { selected.set(months); }
        });
        plans.append(&button);
    }
    form.append(&plans);

    let promo = gtk::Entry::builder().placeholder_text(tr("Промокод (если есть)")).build();
    form.append(&promo);
    let sbp = crate::label(tr("Оплата по СБП"), "muted");
    sbp.add_css_class("metric");
    form.append(&sbp);

    let pay = gtk::Button::with_label(tr("Перейти к оплате СБП"));
    pay.add_css_class("connect");
    form.append(&pay);
    let feedback = crate::left_label("", "muted");
    feedback.set_wrap(true);
    form.append(&feedback);
    pay.connect_clicked({
        let form = form.downgrade();
        let name = account_name.to_owned();
        move |_| {
            let Some(form) = form.upgrade() else { return; };
            let target = recipient.text();
            let target = if target.trim().is_empty() { name.as_str() } else { target.trim() };
            finish_request(&form, &feedback, "payment",
                json!({"account": target, "months": selected.get(), "promo": promo.text().as_str()}),
                String::new(), |result| {
                    let url = payment_url(result)?;
                    gtk::gio::AppInfo::launch_default_for_uri(url.as_str(), None::<&gtk::gio::AppLaunchContext>)
                        .map_err(|error| error.to_string())
                });
        }
    });

    dialog.present();
}

fn open_renewal(parent: &gtk::Window, button: &gtk::Button, name: &str, days: glib::WeakRef<gtk::Label>) {
    match std::env::var("AETHER_PREVIEW_SMOKE").as_deref() {
        Ok("payment") => { show_payment(parent, name); return; }
        Ok("trial-dialog") => { show_trial(parent, name, days); return; }
        _ => {}
    }
    let Ok(request) = request("trial_check", &json!({"account": name})) else {
        show_payment(parent, name);
        return;
    };
    button.set_sensitive(false);
    let (parent_weak, button, name) = (parent.downgrade(), button.downgrade(), name.to_owned());
    crate::net::poll(parent, request, |_| {}, move |result| {
        let (Some(parent), Some(button)) = (parent_weak.upgrade(), button.upgrade()) else { return; };
        button.set_sensitive(true);
        let available = result.and_then(|response| response_for("trial_check", "", &response))
            .is_ok_and(|info| info["available"] == true);
        if available { show_trial(&parent, &name, days); }
        else { show_payment(&parent, &name); }
    });
}

fn show_trial(parent: &gtk::Window, name: &str, days: glib::WeakRef<gtk::Label>) {
    let dialog = gtk::Window::builder().title(tr("Бесплатный период на 7 дней"))
        .transient_for(parent).modal(true).destroy_with_parent(true)
        .default_width(384).resizable(false).build();
    if let Some(app) = parent.application() { dialog.set_application(Some(&app)); }
    dialog.add_css_class("aether");
    let form = gtk::Box::new(gtk::Orientation::Vertical, 10);
    form.set_margin_top(16);
    form.set_margin_bottom(16);
    form.set_margin_start(18);
    form.set_margin_end(18);
    dialog.set_child(Some(&form));
    let intro = crate::left_label(tr("Тебе доступно 7 дней подписки бесплатно. Активировать?"), "muted");
    intro.set_wrap(true);
    intro.set_max_width_chars(42);
    form.append(&intro);
    let activate = gtk::Button::with_label(tr("Активировать 7 дней бесплатно"));
    activate.add_css_class("connect");
    form.append(&activate);
    let payment = gtk::Button::with_label(tr("Перейти к оплате"));
    payment.add_css_class("control");
    form.append(&payment);
    let note = crate::left_label("", "muted");
    note.set_wrap(true);
    note.set_max_width_chars(42);
    note.set_visible(false);
    note.connect_label_notify(|note| note.set_visible(!note.text().is_empty()));
    form.append(&note);

    payment.connect_clicked({
        let (dialog, parent, name) = (dialog.downgrade(), parent.downgrade(), name.to_owned());
        move |_| {
            if let Some(dialog) = dialog.upgrade() { dialog.close(); }
            if let Some(parent) = parent.upgrade() { show_payment(&parent, &name); }
        }
    });
    activate.connect_clicked({
        let form = form.downgrade();
        let name = name.to_owned();
        move |button| {
            let Some(form) = form.upgrade() else { return; };
            let (button, days, name, feedback) =
                (button.downgrade(), days.clone(), name.clone(), note.clone());
            finish_request(&form, &note, "trial", json!({"account": name}), String::new(), move |_| {
                let current = Session::load()?;
                if current.account.as_deref() != Some(name.as_str()) {
                    return Err("Аккаунт изменился. Открой экран заново.".into());
                }
                let renewed = current.days.unwrap_or(0).max(0).saturating_add(7);
                save_settings(json!({"subExpireDays": renewed}))?;
                if let Some(days) = days.upgrade() { show_days(&days, Some(renewed)); }
                if let Some(button) = button.upgrade() { button.set_sensitive(false); }
                feedback.set_text(tr("Триал на 7 дней активирован"));
                Ok(())
            });
        }
    });
    dialog.present();
}

fn show_days(label: &gtk::Label, days: Option<i64>) {
    let text = days.map(|days| format!("Осталось дней: {days}"))
        .unwrap_or_else(|| "Срок подписки пока неизвестен".into());
    label.set_text(&text);
}

fn finish_request(
    form: &gtk::Box, feedback: &gtk::Label, action: &'static str, input: Value, fallback: String,
    finished: impl FnOnce(&Value) -> Result<(), String> + 'static,
) {
    let mut request = match request(action, &input) {
        Ok(request) => request,
        Err(error) => { feedback.set_text(&error); return; }
    };
    form.set_sensitive(false);
    feedback.set_text(tr("Запрос к серверу…"));
    let (form, feedback) = (form.downgrade(), feedback.clone());
    let mut finished = Some(finished);
    glib::timeout_add_local(Duration::from_millis(40), move || {
        let Some(form) = form.upgrade() else { return glib::ControlFlow::Break; };
        let result = match request.poll() {
            Ok(None) => return glib::ControlFlow::Continue,
            Ok(Some(response)) => response_for(action, &fallback, &response),
            Err(error) => Err(error),
        };
        form.set_sensitive(true);
        feedback.set_text("");
        if let Err(error) = result.and_then(|result| finished.take().unwrap()(&result)) {
            feedback.set_text(&error);
        }
        glib::ControlFlow::Break
    });
}

fn request(action: &str, input: &Value) -> Result<Request, String> {
    let command = account::request(action, input)?;
    let mut url = Url::parse("https://mikaela-go.ru/").unwrap();
    url.set_path(command["path"].as_str().ok_or("Не найден путь API")?);
    if let Some(query) = command["query"].as_object() {
        url.query_pairs_mut().extend_pairs(query.iter().filter_map(|(key, value)| Some((key, value.as_str()?))));
    }
    let mut args = json!({"url": url.as_str()});
    if let Some(body) = command.get("body") {
        args["method"] = json!("POST");
        args["headers"] = json!({"Content-Type": "application/json"});
        args["body"] = json!(body.to_string());
    } else {
        args["followRedirects"] = json!(true);
    }
    Request::start(&args)
}

fn response_for(action: &str, fallback: &str, response: &Value) -> Result<Value, String> {
    let status = response["status"].as_u64().unwrap_or(0);
    if status == 0 {
        return Err(if response["timeout"] == true { "Сервер не ответил вовремя".into() }
                   else { "Не удалось подключиться к серверу".into() });
    }
    let body = STANDARD.decode(response["bodyBase64"].as_str().unwrap_or_default())
        .map_err(|_| "Не удалось прочитать ответ сервера")?;
    account::response(action, &json!({
        "status": status, "transportOk": (200..300).contains(&status),
        "body": String::from_utf8_lossy(&body), "fallback": fallback,
    }))
}

fn session_changes(result: &Value) -> Result<Value, String> {
    let account = result["account"].as_str().filter(|value| !value.trim().is_empty())
        .ok_or("Сервер не вернул аккаунт")?;
    let token = result["data"]["token"].as_str().filter(|token| !token.is_empty())
        .map(str::to_owned).unwrap_or_else(|| format!("valid_auth_token_{account}"));
    let mut changes = json!({"userEmail": account, "userToken": token, "isLoggedIn": true});
    if let Some(url) = result["data"]["subscription_url"].as_str() {
        let valid = Url::parse(url).is_ok_and(|parsed| {
            parsed.scheme() == "https" && parsed.host_str() == Some("mikaela-go.ru")
                && parsed.path().starts_with("/sub/") && parsed.username().is_empty() && parsed.password().is_none()
        });
        if valid { changes["subscriptionUrl"] = json!(url); }
    }
    Ok(changes)
}

fn payment_url(result: &Value) -> Result<Url, String> {
    Url::parse(result["url"].as_str().unwrap_or_default()).ok()
        .filter(|url| url.scheme() == "https" && url.host().is_some()
            && url.username().is_empty() && url.password().is_none())
        .ok_or_else(|| "Сервер вернул некорректную ссылку оплаты".to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(status: u16, body: &str) -> Value {
        json!({"status": status, "bodyBase64": STANDARD.encode(body)})
    }

    #[test]
    fn account_response_creates_session_only_on_success() {
        let success = fixture(200, r#"{"username":"demo","token":"fixture"}"#);
        let result = response_for("login", "fallback", &success).unwrap();
        let changes = session_changes(&result).unwrap();
        assert_eq!(changes["userEmail"], "demo");
        assert_eq!(changes["userToken"], "fixture");
        assert_eq!(changes["isLoggedIn"], true);
        assert!(response_for("login", "fallback", &fixture(401, "{}")).is_err());
    }

    #[test]
    fn handles_challenge_trial_and_payment_without_mutating_settings() {
        let challenge = response_for("register", "demo", &fixture(202, r#"{"challenge_id":"test"}"#)).unwrap();
        assert_eq!(challenge["challenge"], "test");
        assert!(session_changes(&challenge).is_err());
        let confirmed = response_for("confirm", "demo", &fixture(200, "{}")).unwrap();
        assert_eq!(session_changes(&confirmed).unwrap()["userEmail"], "demo");
        let linked = response_for("link", "demo", &fixture(200, "{}")).unwrap();
        assert_eq!(session_changes(&linked).unwrap()["userEmail"], "demo");
        let linked_by_email = response_for("link", "demo@example.com", &fixture(200, r#"{"username":"demo","token":"fixture"}"#)).unwrap();
        assert_eq!(session_changes(&linked_by_email).unwrap()["userEmail"], "demo");
        assert_eq!(response_for("trial_check", "", &fixture(200, r#"{"available":true}"#)).unwrap()["available"], true);
        assert!(response_for("trial", "", &fixture(409, "{}")).is_err());
        let payment = response_for("payment", "", &fixture(200, r#"{"payment_url":"https://example.org/pay"}"#)).unwrap();
        assert_eq!(payment_url(&payment).unwrap().host_str(), Some("example.org"));
        assert!(payment_url(&json!({"url": "file:///tmp/example"})).is_err());
    }
}
