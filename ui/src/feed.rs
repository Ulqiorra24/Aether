use crate::locale::tr;
use aether_core::{app_data, http::Request};
use gtk::prelude::*;
use serde_json::{json, Value};
use std::{cell::{Cell, RefCell}, rc::Rc, time::{Duration, SystemTime, UNIX_EPOCH}};
use url::Url;

use crate::{data::{load_settings, save_settings, Session}, net};

pub fn page(support: bool) -> (gtk::Box, gtk::Button) {
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 12);
    for margin in [gtk::Widget::set_margin_top, gtk::Widget::set_margin_bottom] {
        margin(layout.upcast_ref(), 16);
    }
    layout.set_margin_start(16);
    layout.set_margin_end(16);
    let header = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let heading = crate::left_label(tr(if support { "Поддержка" } else { "Новости и важные обновления" }), "status");
    heading.set_hexpand(true);
    header.append(&heading);
    layout.append(&header);
    let view = gtk::Box::new(gtk::Orientation::Vertical, 10);
    let scroll = gtk::ScrolledWindow::builder().child(&view).vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::Never).build();
    layout.append(&scroll);
    let feedback = gtk::Label::new(None);
    feedback.set_wrap(true);
    feedback.set_xalign(0.0);
    layout.append(&feedback);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let refresh = gtk::Button::with_label(tr("Обновить"));
    refresh.add_css_class("control");
    actions.append(&refresh);
    let mark = gtk::Button::with_label(if support { "Очистить историю" } else { "Отметить прочитанным" });
    mark.add_css_class("control");
    mark.set_sensitive(false);
    actions.append(&mark);
    header.append(&actions);

    let account = Session::load().ok().and_then(|session| session.account);
    let scope = account.as_deref().map(username).unwrap_or_default().to_lowercase();
    let seen = Rc::new(Cell::new((0_i64, 0_i64)));
    let refreshing = Rc::new(Cell::new(false));
    let rendered = Rc::new(RefCell::new(None::<Value>));
    refresh.connect_clicked({
        let (owner, feedback, account, scope, view, mark, seen, busy) =
            (layout.downgrade(), feedback.clone(), account.clone(), scope.clone(), view.clone(), mark.clone(), seen.clone(), refreshing.clone());
        let rendered = rendered.clone();
        let scroll = scroll.clone();
        move |_| {
            let Some(owner) = owner.upgrade() else { return; };
            if busy.get() { return; }
            let request = match request(support, account.as_deref(), None) {
                Ok(request) => request,
                Err(error) => { feedback.set_text(&error); return; }
            };
            busy.set(true);
            let (feedback, scope, view, mark, seen, busy) =
                (feedback.clone(), scope.clone(), view.clone(), mark.clone(), seen.clone(), busy.clone());
            let rendered = rendered.clone();
            let scroll = scroll.clone();
            net::poll(&owner, request, |_| {}, move |result| {
                busy.set(false);
                if let Ok(response) = &result {
                    let status = response["status"].as_u64().unwrap_or(0);
                    if !(200..300).contains(&status) {
                        crate::logs::write("SVC", &format!("Ошибка {} (HTTP {status})", if support { "поддержки" } else { "новостей" }));
                    }
                }
                match result.and_then(net::json).and_then(|data| format_feed(support, &scope, &data)) {
                    Ok((items, max_id, newest)) => {
                        if rendered.borrow().as_ref() != Some(&items) {
                            let adjustment = scroll.vadjustment();
                            let at_end = adjustment.upper() - adjustment.value() - adjustment.page_size() < 32.0;
                            render(&view, support, &items);
                            *rendered.borrow_mut() = Some(items);
                            if support && at_end {
                                gtk::glib::idle_add_local_once(move || {
                                    adjustment.set_value((adjustment.upper() - adjustment.page_size()).max(0.0));
                                });
                            }
                        }
                        seen.set((max_id, newest));
                        mark.set_sensitive(max_id > 0 || support && newest > 0);
                        feedback.set_text("");
                    }
                    Err(error) => feedback.set_text(&error),
                }
            });
        }
    });

    mark.connect_clicked({
        let (feedback, refresh) = (feedback.clone(), refresh.downgrade());
        move |_| {
            let (id, timestamp) = seen.get();
            let changes = if support {
                json!({format!("last_cleared_support_{scope}"): if timestamp > 0 { timestamp } else { now() },
                       format!("last_cleared_support_id_{scope}"): id})
            } else {
                json!({"last_read_news_id": id})
            };
            let result = load_settings().map(|old| {
                let mut changes = changes;
                let fields = changes.as_object_mut().unwrap();
                for (key, value) in fields {
                    *value = json!(value.as_i64().unwrap_or(0).max(old[key.as_str()].as_i64().unwrap_or(0)));
                }
                changes
            }).and_then(save_settings);
            match result {
                Ok(()) => { if let Some(refresh) = refresh.upgrade() { refresh.emit_clicked(); } }
                Err(error) => feedback.set_text(&error),
            }
        }
    });

    if support {
        let message = gtk::Entry::builder().placeholder_text(tr("Сообщение в поддержку")).hexpand(true).build();
        let send = gtk::Button::with_label(tr("Отправить"));
        send.add_css_class("connect");
        let composer = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        composer.append(&message);
        composer.append(&send);
        layout.append(&composer);
        send.set_sensitive(account.is_some());
        send.connect_clicked({
            let (owner, refresh) = (layout.downgrade(), refresh.downgrade());
            let feedback = feedback.clone();
            move |send| {
                let Some(owner) = owner.upgrade() else { return; };
                let text = message.text().trim().to_owned();
                if text.is_empty() { feedback.set_text(tr("Введи сообщение")); return; }
                let request = match request(true, account.as_deref(), Some(&text)) {
                    Ok(request) => request,
                    Err(error) => { feedback.set_text(&error); return; }
                };
                send.set_sensitive(false);
                let (send, message, feedback, refresh) =
                    (send.downgrade(), message.clone(), feedback.clone(), refresh.clone());
                net::poll(&owner, request, |_| {}, move |result| {
                    if let Some(send) = send.upgrade() { send.set_sensitive(true); }
                    match result.and_then(|value| {
                        if (200..300).contains(&value["status"].as_u64().unwrap_or_default()) { Ok(()) }
                        else { net::json(value).map(|_| ()) }
                    }) {
                        Ok(()) => {
                            if message.text().trim() == text { message.set_text(""); }
                            feedback.set_text(tr("Сообщение отправлено"));
                            crate::logs::write("PUSH", "Сообщение в поддержку отправлено");
                            if let Some(refresh) = refresh.upgrade() { refresh.emit_clicked(); }
                        }
                        Err(error) => feedback.set_text(&error),
                    }
                });
            }
        });
    }
    if std::env::var("AETHER_PREVIEW_SMOKE").as_deref() != Ok("views") {
        layout.connect_map({
            let refresh = refresh.downgrade();
            move |_| {
                if let Some(refresh) = refresh.upgrade() { refresh.emit_clicked(); }
            }
        });
        let refresh = refresh.downgrade();
        let page = layout.downgrade();
        gtk::glib::timeout_add_local(Duration::from_secs(4), move || {
            let (Some(page), Some(refresh)) = (page.upgrade(), refresh.upgrade()) else {
                return gtk::glib::ControlFlow::Break;
            };
            if page.is_mapped() { refresh.emit_clicked(); }
            gtk::glib::ControlFlow::Continue
        });
    }
    (layout, refresh)
}

fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs() as i64
}

fn username(account: &str) -> &str {
    account.split('@').next().filter(|value| !value.is_empty()).unwrap_or(account)
}

fn request(support: bool, account: Option<&str>, message: Option<&str>) -> Result<Request, String> {
    let mut url = Url::parse(if support { "https://mikaela-go.ru/api/support" } else { "https://mikaela-go.ru/api/news" }).unwrap();
    if let Some(message) = message {
        let account = account.ok_or("Войди в аккаунт")?;
        return Request::start(&json!({"url": url.as_str(), "method": "POST",
            "headers": {"Accept": "application/json", "Content-Type": "application/json"},
            "body": json!({"email": account, "username": username(account), "message": message}).to_string()}));
    }
    if support {
        let account = account.ok_or("Войди в аккаунт, чтобы открыть чат")?;
        url.query_pairs_mut().append_pair("email", account).append_pair("username", username(account));
    }
    Request::start(&json!({"url": url.as_str(), "followRedirects": true, "headers": {"Accept": "application/json"}}))
}

fn format_feed(support: bool, scope: &str, data: &Value) -> Result<(Value, i64, i64), String> {
    let settings = load_settings()?;
    let entries = if data.is_array() { data } else if support { &data["messages"] } else { &data["news"] };
    let action = if support { "support" } else { "news" };
    let mapped = app_data::transform(action, &json!({
        "items": entries, "lastRead": settings["last_read_news_id"],
        "clearedTime": settings[format!("last_cleared_support_{scope}")],
        "clearedId": settings[format!("last_cleared_support_id_{scope}")],
    }))?;
    let mut newest = 0;
    let mut id = 0;
    for item in mapped["items"].as_array().into_iter().flatten() {
        id = id.max(item["id"].as_i64().unwrap_or(0));
        newest = newest.max(item["createdAt"].as_i64().unwrap_or(0));
    }
    Ok((mapped["items"].clone(), id, newest))
}

fn render(view: &gtk::Box, support: bool, items: &Value) {
    while let Some(child) = view.first_child() { view.remove(&child); }
    let entries = items.as_array().map(Vec::as_slice).unwrap_or_default();
    if entries.is_empty() { view.append(&crate::left_label(tr("Пока нет записей"), "muted")); }
    for item in entries {
        let text = crate::left_label(item["text"].as_str().unwrap_or_default(), "feed-text");
        text.set_wrap(true);
        text.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        text.set_selectable(true);
        if support {
            let from_support = item["isAdmin"] == true;
            text.set_max_width_chars(55);
            let bubble = gtk::Box::new(gtk::Orientation::Vertical, 4);
            bubble.add_css_class(if from_support { "bubble-in" } else { "bubble-out" });
            bubble.set_halign(if from_support { gtk::Align::Start } else { gtk::Align::End });
            bubble.append(&crate::left_label(tr(if from_support { "Поддержка" } else { "Я" }), "bubble-author"));
            bubble.append(&text);
            view.append(&bubble);
        } else {
            let card = gtk::Box::new(gtk::Orientation::Vertical, 8);
            card.add_css_class("card");
            let headline = gtk::Box::new(gtk::Orientation::Horizontal, 8);
            let title = crate::left_label(item["title"].as_str().unwrap_or("Новость Aether"), "news-title");
            title.set_hexpand(true);
            headline.append(&title);
            if let Some(timestamp) = item["timestamp"].as_i64().filter(|value| *value > 0) {
                if let Ok(date) = gtk::glib::DateTime::from_unix_local(timestamp).and_then(|date| date.format("%d.%m.%Y %H:%M")) {
                    headline.append(&crate::left_label(&date, "muted"));
                }
            }
            card.append(&headline);
            card.append(&text);
            view.append(&card);
        }
    }
}
