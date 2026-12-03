use crate::locale::tr;
use gtk::{gdk, gio, glib, prelude::*};
use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::Duration;
use std::sync::atomic::{AtomicBool, Ordering};

mod account;
mod connection;
mod data;
mod desktop;
mod locale;
mod logs;
mod feed;
mod net;
mod preferences;
mod toast;
mod updater;

const VERSION: &str = include_str!("../../VERSION");
static TERMINATING: AtomicBool = AtomicBool::new(false);

extern "C" fn terminate(_: libc::c_int) {
    TERMINATING.store(true, Ordering::Relaxed);
}

fn main() -> glib::ExitCode {
    let args: Vec<_> = std::env::args_os().collect();
    if args.get(1).is_some_and(|arg| arg == "--apply-update") {
        let Some(root) = args.get(2) else {
            eprintln!("Не указан каталог обновления");
            return glib::ExitCode::FAILURE;
        };
        return match aether_core::update::apply_privileged(std::path::Path::new(root)) {
            Ok(()) => glib::ExitCode::SUCCESS,
            Err(error) => { eprintln!("{error}"); glib::ExitCode::FAILURE }
        };
    }
    if args.get(1).is_some_and(|arg| arg == "--apply-deb-update") {
        let (Some(package), Some(version)) = (args.get(2), args.get(3)) else {
            eprintln!("Не указан DEB-пакет или версия обновления");
            return glib::ExitCode::FAILURE;
        };
        return match aether_core::update::apply_deb_privileged(std::path::Path::new(package), &version.to_string_lossy()) {
            Ok(()) => glib::ExitCode::SUCCESS,
            Err(error) => { eprintln!("{error}"); glib::ExitCode::FAILURE }
        };
    }
    if std::env::args().any(|arg| arg == "--build-toolkit") {
        println!("GTK4");
        return glib::ExitCode::SUCCESS;
    }
    if std::env::args().any(|arg| arg == "--version") {
        println!("Aether {}", VERSION.trim());
        return glib::ExitCode::SUCCESS;
    }
    // The installer sends SIGTERM only to the source-tree build. Let GTK release Xray first.
    unsafe { libc::signal(libc::SIGTERM, terminate as *const () as libc::sighandler_t); }
    let app = gtk::Application::builder()
        .application_id(if std::env::var_os("AETHER_PREVIEW_SMOKE").is_some() { "ru.mikaela.Aether.Test" } else { "ru.mikaela.Aether" })
        .build();
    app.connect_activate(build);
    app.run()
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label
}

fn left_label(text: &str, class: &str) -> gtk::Label {
    let widget = label(text, class);
    widget.set_xalign(0.0);
    widget
}

fn brand_icon(height: i32) -> gtk::Widget {
    let loader = gtk::gdk_pixbuf::PixbufLoader::new();
    if loader.write(include_bytes!("../../desktop/aether-shield.png")).and_then(|_| loader.close()).is_ok() {
        if let Some(pixbuf) = loader.pixbuf().and_then(|image| {
            let width = (image.width() * height / image.height()).max(1);
            image.scale_simple(width, height, gtk::gdk_pixbuf::InterpType::Bilinear)
        }) {
            let picture = gtk::Picture::for_paintable(&gdk::Texture::for_pixbuf(&pixbuf));
            picture.set_can_shrink(false);
            picture.set_size_request(pixbuf.width(), pixbuf.height());
            picture.set_halign(gtk::Align::Center);
            picture.set_valign(gtk::Align::Center);
            return picture.upcast();
        }
    }
    let fallback = gtk::Image::from_icon_name("network-vpn-symbolic");
    fallback.set_pixel_size(height);
    fallback.upcast()
}

fn nav_button(icon: &str, tone: &str, text: &str) -> gtk::Button {
    let button = gtk::Button::new();
    button.add_css_class("nav");
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let image = gtk::Image::from_icon_name(icon);
    image.set_pixel_size(17);
    image.add_css_class("nav-icon");
    image.add_css_class(tone);
    row.append(&image);
    row.append(&left_label(tr(text), "nav-label"));
    button.set_child(Some(&row));
    button
}

#[derive(Clone, Default)]
struct RefreshGroup {
    buttons: Rc<RefCell<Vec<glib::WeakRef<gtk::Button>>>>,
    dispatching: Rc<Cell<bool>>,
}

impl RefreshGroup {
    fn register(&self, button: &gtk::Button) {
        self.buttons.borrow_mut().retain(|button| button.upgrade().is_some());
        self.buttons.borrow_mut().push(button.downgrade());
        let group = self.clone();
        button.connect_clicked(move |source| {
            if group.dispatching.replace(true) { return; }
            let buttons: Vec<_> = group.buttons.borrow().iter().filter_map(glib::WeakRef::upgrade).collect();
            for button in buttons {
                if button != *source { button.emit_clicked(); }
            }
            group.dispatching.set(false);
        });
    }

    fn refresh_all(&self) {
        if let Some(button) = self.buttons.borrow().iter().find_map(glib::WeakRef::upgrade) {
            button.emit_clicked();
        }
    }
}

type FeedRefreshes = Rc<RefCell<Vec<glib::WeakRef<gtk::Button>>>>;

fn refresh_feeds(refreshes: &FeedRefreshes) {
    let buttons: Vec<_> = refreshes.borrow().iter().filter_map(glib::WeakRef::upgrade).collect();
    for button in buttons { button.emit_clicked(); }
}

fn replace_feed_pages(pages: &gtk::Stack, refreshes: &FeedRefreshes) {
    let selected = pages.visible_child_name();
    for (name, support) in [("news", false), ("support", true)] {
        if let Some(old) = pages.child_by_name(name) { pages.remove(&old); }
        let (page, refresh) = feed::page(support);
        refreshes.borrow_mut().push(refresh.downgrade());
        pages.add_named(&page, Some(name));
    }
    if let Some(selected) = selected { pages.set_visible_child_name(&selected); }
}

struct SessionUi {
    views: glib::WeakRef<gtk::Stack>,
    profile: glib::WeakRef<gtk::Box>,
    reset: Rc<dyn Fn()>,
    toasts: Rc<toast::Toasts>,
}

impl SessionUi {
    fn render(self: &Rc<Self>, show_client: bool) {
        let (Some(views), Some(profile)) = (self.views.upgrade(), self.profile.upgrade()) else { return; };
        let session = self.clone();
        let changed: Rc<dyn Fn()> = Rc::new(move || {
            let session = session.clone();
            glib::idle_add_local_once(move || {
                let (message, seconds) = if signed_in() {
                    ("Успешный вход в аккаунт", 3)
                } else {
                    ("Вы вышли из аккаунта", 5)
                };
                session.toasts.replace(tr(message), seconds);
                session.render(false);
                (session.reset)();
            });
        });

        if let Some(old) = profile.first_child() { profile.remove(&old); }
        let page = account::page(changed.clone());
        page.set_vexpand(true);
        profile.append(&page);
        if show_client || signed_in() {
            views.set_visible_child_name("client");
            if let Some(old) = views.child_by_name("auth") { views.remove(&old); }
        } else {
            if let Some(old) = views.child_by_name("auth") { views.remove(&old); }
            views.add_named(&account::auth_page(changed), Some("auth"));
            views.set_visible_child_name("auth");
        }
    }
}

fn signed_in() -> bool {
    data::Session::load().ok().is_some_and(|session| session.account.is_some())
}

fn selected_index(list: &gtk::ListBox) -> usize {
    list.selected_row().map_or(usize::MAX, |row| row.index() as usize)
}

fn clear_server_rows(list: &gtk::ListBox) {
    while let Some(row) = list.row_at_index(0) { list.remove(&row); }
}

fn server_row(node: &data::NodeDetails) -> (gtk::Box, gtk::Label, gtk::Label) {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("server-row");
    let info = gtk::Box::new(gtk::Orientation::Vertical, 3);
    info.set_hexpand(true);
    info.append(&left_label(&data::display_name(&node.name), "heading"));
    let protocol = left_label(&node.protocol, "muted");
    info.append(&protocol);
    row.append(&info);
    let latency = label("—", "muted");
    latency.set_width_chars(8);
    latency.set_xalign(1.0);
    row.append(&latency);
    let indicator = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    indicator.add_css_class("server-radio");
    indicator.set_valign(gtk::Align::Center);
    row.append(&indicator);
    (row, latency, protocol)
}

fn page_box() -> gtk::Box {
    let body = gtk::Box::new(gtk::Orientation::Vertical, 20);
    body.set_margin_start(28);
    body.set_margin_end(28);
    body.set_margin_top(26);
    body.set_margin_bottom(28);
    body
}

fn build(app: &gtk::Application) {
    if let Some(window) = app.windows().into_iter().find(|window| window.is::<gtk::ApplicationWindow>()) {
        window.present();
        return;
    }
    if std::env::var_os("AETHER_PREVIEW_SMOKE").is_none() {
        logs::write("APP", "Клиент GTK запущен");
    }
    let display = gdk::Display::default().expect("GTK display");
    let window = gtk::ApplicationWindow::builder()
        .application(app)
        .title("Aether VPN")
        .default_width(740)
        .default_height(570)
        .build();
    window.add_css_class("aether");
    desktop::theme(&window, &display);
    let tray_enabled = Rc::new(Cell::new(false));
    let tray = desktop::tray(&window, tray_enabled.clone());
    let tray_available = tray.is_some();
    if let Some((bus, registrations)) = tray {
        let registrations = RefCell::new(Some(registrations));
        window.connect_destroy(move |_| {
            if let Some(registrations) = registrations.borrow_mut().take() {
                for registration in registrations { let _ = bus.unregister_object(registration); }
            }
        });
    }
    window.connect_close_request(move |window| {
        if tray_available {
            window.hide();
            glib::Propagation::Stop
        } else {
            glib::Propagation::Proceed
        }
    });

    let shell = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let session_views = gtk::Stack::new();
    session_views.add_named(&shell, Some("client"));
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&session_views));
    window.set_child(Some(&overlay));
    let toasts = toast::Toasts::attach(&overlay);
    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 6);
    sidebar.add_css_class("sidebar");
    sidebar.set_width_request(215);
    shell.append(&sidebar);

    let brand = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    brand.add_css_class("brand");
    brand.append(&brand_icon(30));
    let brand_text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    brand_text.append(&left_label("AETHER", "brand-title"));
    brand_text.append(&left_label("Linux Edition", "muted"));
    brand.append(&brand_text);
    sidebar.append(&brand);
    sidebar.append(&gtk::Separator::new(gtk::Orientation::Horizontal));

    let pages = gtk::Stack::new();
    let refresh_group = RefreshGroup::default();
    let feed_refreshes = FeedRefreshes::default();
    pages.set_hexpand(true);
    shell.append(&pages);
    let home = nav_button("weather-storm-symbolic", "icon-gold", "Главная");
    let servers = nav_button("web-browser-symbolic", "icon-cyan", "Серверы");
    let news_button = nav_button("text-x-generic-symbolic", "icon-lilac", "Новости");
    let support_button = nav_button("chat-message-new-symbolic", "icon-lilac", "Поддержка");
    let account_button = nav_button("avatar-default-symbolic", "icon-cyan", "Профиль");
    let settings_button = nav_button("preferences-system-symbolic", "icon-slate", "Настройки");
    let navigation = [
        (&home, "home"), (&servers, "servers"), (&news_button, "news"),
        (&support_button, "support"), (&account_button, "profile"), (&settings_button, "settings"),
    ];
    for (button, page) in navigation {
        let pages = pages.downgrade();
        button.connect_clicked(move |_| {
            if let Some(pages) = pages.upgrade() { pages.set_visible_child_name(page); }
        });
        sidebar.append(button);
    }
    home.add_css_class("selected");
    pages.connect_visible_child_name_notify({
        let buttons = navigation.map(|(button, name)| (button.downgrade(), name));
        move |pages| {
            let active = pages.visible_child_name();
            for (button, name) in &buttons {
                if let Some(button) = button.upgrade() {
                    if active.as_deref() == Some(*name) { button.add_css_class("selected"); }
                    else { button.remove_css_class("selected"); }
                }
            }
        }
    });

    let spacer = gtk::Box::new(gtk::Orientation::Vertical, 0);
    spacer.set_vexpand(true);
    sidebar.append(&spacer);
    let footer = gtk::Box::new(gtk::Orientation::Vertical, 4);
    footer.add_css_class("metric");
    footer.add_css_class("sidebar-footer");
    footer.append(&left_label(&format!("Aether · {}", VERSION.trim()), "footer-version"));
    let core = connection::core_version().map_or_else(
        || tr("Ядро Xray · недоступно").to_owned(),
        |version| format!("{} · v{version}", tr("Ядро Xray")),
    );
    footer.append(&left_label(&core, "footer-core"));
    let divider = gtk::Separator::new(gtk::Orientation::Horizontal);
    divider.add_css_class("footer-divider");
    footer.append(&divider);
    let update_notice = left_label("", "footer-update");
    update_notice.set_wrap(true);
    update_notice.set_visible(false);
    footer.append(&update_notice);
    let status_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let status_dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    status_dot.set_valign(gtk::Align::Center);
    status_dot.add_css_class("status-dot");
    status_row.append(&status_dot);
    let state_text = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let sidebar_status = left_label(tr("Отключен"), "footer-state");
    let sidebar_hint = left_label(tr("Готов к работе"), "footer-hint");
    state_text.append(&sidebar_status);
    state_text.append(&sidebar_hint);
    status_row.append(&state_text);
    footer.append(&status_row);
    sidebar.append(&footer);

    let body = page_box();
    pages.add_named(&body, Some("home"));
    let server_page = page_box();
    pages.add_named(&server_page, Some("servers"));
    replace_feed_pages(&pages, &feed_refreshes);
    pages.set_visible_child_name("home");

    let private_space = label(tr("Ваше личное пространство"), "home-pill");
    private_space.set_halign(gtk::Align::Center);
    body.append(&private_space);
    let hero = gtk::Box::new(gtk::Orientation::Vertical, 8);
    hero.add_css_class("hero");
    hero.set_vexpand(true);
    hero.set_valign(gtk::Align::Center);
    let status = label("Готовы к подключению", "status");
    let note = label("Сетевая защита отключена", "muted");
    note.set_wrap(true);
    note.set_justify(gtk::Justification::Center);
    let connect = gtk::Button::new();
    connect.add_css_class("power");
    connect.set_size_request(156, 156);
    connect.set_halign(gtk::Align::Center);
    connect.set_valign(gtk::Align::Center);
    connect.set_vexpand(false);
    connect.set_action_name(Some("win.toggle"));
    connect.set_tooltip_text(Some(tr("Подключить")));
    connect.set_child(Some(&brand_icon(49)));
    let ring = gtk::Box::new(gtk::Orientation::Vertical, 0);
    ring.add_css_class("power-ring");
    ring.append(&connect);
    let power = gtk::AspectFrame::new(0.5, 0.5, 1.0, false);
    power.set_halign(gtk::Align::Center);
    power.set_valign(gtk::Align::Center);
    power.set_size_request(196, 196);
    power.set_margin_bottom(4);
    power.set_child(Some(&ring));
    hero.append(&power);
    hero.append(&status);
    hero.append(&note);
    let subscription_days = label("", "home-pill");
    data::watch_subscription_days(&subscription_days, |label, days| {
        label.set_visible(days.is_some());
        if let Some(days) = days {
            label.set_text(&format!("●  {}: {days}", tr("Осталось дней")));
        }
    });
    let subscription = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    subscription.set_halign(gtk::Align::Center);
    subscription.set_margin_top(6);
    subscription.append(&subscription_days);
    let renew = gtk::Button::from_icon_name("view-refresh-symbolic");
    renew.add_css_class("subscription-refresh");
    renew.set_tooltip_text(Some(tr("Обновить подписку")));
    subscription.append(&renew);
    hero.append(&subscription);
    let subscription_notice = label("", "muted");
    subscription_notice.set_wrap(true);
    subscription_notice.set_visible(false);
    hero.append(&subscription_notice);
    renew.connect_clicked({
        let notice = subscription_notice.downgrade();
        move |button| {
            let Some(notice) = notice.upgrade() else { return; };
            let result = data::Session::load().and_then(|session| {
                session.subscription().map(|request| (session.account, request))
            });
            let (account, request) = match result {
                Ok(value) => value,
                Err(error) => { notice.set_text(&error); notice.set_visible(true); return; }
            };
            notice.set_text(tr("Обновление подписки…"));
            notice.set_visible(true);
            button.set_sensitive(false);
            let (button_weak, notice) = (button.downgrade(), notice.downgrade());
            net::poll(button, request, |_| {}, move |result| {
                let (Some(button), Some(notice)) =
                    (button_weak.upgrade(), notice.upgrade()) else { return; };
                button.set_sensitive(true);
                if data::Session::load().ok().and_then(|session| session.account) != account {
                    notice.set_visible(false);
                    return;
                }
                let result = result.and_then(|response| {
                    let status = response["status"].as_u64().unwrap_or_default();
                    if status != 200 { return Err(tr("Не удалось обновить подписку").to_owned()); }
                    let remaining = data::subscription_days(&response)
                        .ok_or_else(|| tr("Сервер не вернул срок подписки").to_owned())?;
                    data::save_settings(serde_json::json!({"subExpireDays": remaining}))
                });
                match result {
                    Ok(()) => notice.set_visible(false),
                    Err(error) => { notice.set_text(&error); notice.set_visible(true); }
                }
            });
        }
    });
    refresh_group.register(&renew);
    body.append(&hero);

    let card = gtk::Box::new(gtk::Orientation::Vertical, 12);
    card.add_css_class("card");
    let server = left_label(tr("Серверы подписки"), "status");
    server.set_xalign(0.0);
    server_page.append(&server);
    let select = gtk::ListBox::new();
    select.add_css_class("server-list");
    select.set_selection_mode(gtk::SelectionMode::Single);
    select.set_sensitive(false);
    let list_scroll = gtk::ScrolledWindow::builder().child(&select)
        .hscrollbar_policy(gtk::PolicyType::Never).vexpand(true).build();
    let refresh = gtk::Button::with_label(tr("Обновить список"));
    refresh.add_css_class("control");
    refresh.set_halign(gtk::Align::Start);
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    let grouped = gtk::ToggleButton::with_label(tr("Умный режим"));
    let all = gtk::ToggleButton::with_label(tr("Все протоколы"));
    all.set_group(Some(&grouped));
    let use_groups = preferences::Preferences::load().is_ok_and(|prefs| prefs.grouped_nodes);
    grouped.set_active(use_groups);
    all.set_active(!use_groups);
    for (button, value) in [(&grouped, true), (&all, false)] {
        button.add_css_class("control");
        actions.append(button);
        let refresh = refresh.downgrade();
        button.connect_toggled(move |button| {
            if button.is_active() && data::save_settings(serde_json::json!({"gtkGroupedNodes": value})).is_ok() {
                if let Some(refresh) = refresh.upgrade() { refresh.emit_clicked(); }
            }
        });
    }
    actions.append(&refresh);
    let ping = gtk::Button::with_label(tr("Проверить пинг"));
    ping.add_css_class("control");
    ping.set_sensitive(false);
    actions.append(&ping);
    server_page.append(&actions);
    let feedback = label("", "muted");
    feedback.set_xalign(0.0);
    feedback.set_wrap(true);
    server_page.append(&feedback);
    server_page.append(&list_scroll);
    let network = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let network_labels = gtk::Box::new(gtk::Orientation::Vertical, 2);
    network_labels.set_hexpand(true);
    network_labels.append(&left_label(tr("Скорость сети"), "muted"));
    let chosen = left_label(tr("Автовыбор (Быстрейший)"), "heading");
    network_labels.append(&chosen);
    let active_route = left_label("", "muted");
    active_route.set_visible(false);
    network_labels.append(&active_route);
    network.append(&network_labels);
    let jump = gtk::Button::with_label(tr("Серверы ›"));
    jump.add_css_class("control");
    jump.connect_clicked({
        let pages = pages.downgrade();
        move |_| {
            if let Some(pages) = pages.upgrade() { pages.set_visible_child_name("servers"); }
        }
    });
    network.append(&jump);
    card.append(&network);
    let rates = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    rates.set_homogeneous(true);
    let down = label("0 Б/с", "heading");
    let up = label("0 Б/с", "heading");
    for (caption, value) in [("Загрузка", &down), ("Отдача", &up)] {
        let metric = gtk::Box::new(gtk::Orientation::Vertical, 6);
        metric.add_css_class("metric");
        metric.append(&label(tr(caption), "muted"));
        metric.append(value);
        rates.append(&metric);
    }
    card.append(&rates);
    body.append(&card);

    let nodes = Rc::new(RefCell::new(Vec::<data::NodeDetails>::new()));
    let latency_labels = Rc::new(RefCell::new(Vec::<(gtk::Label, gtk::Label)>::new()));
    let connection = Rc::new(RefCell::new(connection::Connection::default()));
    let pending_connect = Rc::new(Cell::new(false));
    ping.connect_clicked({
        let connection = connection.clone();
        let pending_connect = pending_connect.clone();
        let select = select.clone();
        let nodes = nodes.clone();
        let labels = latency_labels.clone();
        move |button| {
            let targets = {
                let active = connection.borrow();
                nodes.borrow().iter().zip(labels.borrow().iter())
                    .map(|(node, (latency, _))| {
                        let running = active.active_uri().filter(|_| {
                            node.automatic && active.active_name() == Some(node.name.as_str())
                        });
                        let candidates = running.and_then(|uri| {
                            node.candidates.iter().find(|candidate| data::profile_identity(candidate) == uri)
                        }).map_or_else(|| node.candidates.clone(), |uri| vec![uri.clone()]);
                        (candidates, node.automatic, latency.clone())
                    }).collect()
            };
            let (profiles, labels) = (nodes.clone(), labels.clone());
            let (nodes, connection, pending, select) =
                (nodes.clone(), connection.clone(), pending_connect.clone(), select.clone());
            net::measure_latency(button, targets, move |index, uri| {
                let mut nodes = profiles.borrow_mut();
                let node = &mut nodes[index];
                if node.set_profile(uri).is_some() {
                    labels.borrow()[index].1.set_text(&node.protocol);
                }
            }, move || {
                if !pending.replace(false) { return; }
                if let Some(node) = nodes.borrow().get(selected_index(&select)) {
                    let mut connection = connection.borrow_mut();
                    if connection.owns_tunnel() {
                        if let Err(error) = connection.switch(node) {
                            crate::logs::write("TUN", &error);
                        }
                    } else {
                        connection.start(node);
                    }
                }
            });
        }
    });
    let updating_selection = Rc::new(Cell::new(false));
    let auto_connect = Rc::new(Cell::new(std::env::var_os("AETHER_PREVIEW_SMOKE").is_none()));
    select.connect_row_selected({
        let updating = updating_selection.clone();
        let nodes = nodes.clone();
        let feedback = feedback.clone();
        let chosen = chosen.clone();
        let connection = connection.clone();
        let pending_connect = pending_connect.clone();
        let ping = ping.clone();
        move |select, _| {
            if updating.get() { return; }
            if let Some(node) = nodes.borrow().get(selected_index(select)) {
                let mut connection = connection.borrow_mut();
                feedback.set_text("");
                if connection.owns_tunnel() && node.automatic && !ping.is_sensitive() {
                    pending_connect.set(true);
                } else if connection.owns_tunnel() {
                    pending_connect.set(false);
                    if let Err(error) = connection.switch(node) {
                        feedback.set_text(&error);
                        if let Some(uri) = connection.active_uri() {
                            let index = nodes.borrow().iter().position(|node| node.contains_profile(uri));
                            updating.set(true);
                            select.select_row(index.and_then(|index| select.row_at_index(index as i32)).as_ref());
                            updating.set(false);
                            return;
                        }
                    }
                }
                chosen.set_text(&format!("{}: {}", tr("Сервер"), data::display_name(&node.name)));
                if let Err(error) = data::save_settings(serde_json::json!({"selectedServer": node.name})) {
                    feedback.set_text(&error);
                }
            }
        }
    });
    select.connect_row_activated({
        let nodes = nodes.clone();
        let connection = connection.clone();
        let feedback = feedback.clone();
        let pending_connect = pending_connect.clone();
        let ping = ping.clone();
        move |_, row| {
            let Some(index) = usize::try_from(row.index()).ok() else { return; };
            let nodes = nodes.borrow();
            let Some(node) = nodes.get(index) else { return; };
            let mut connection = connection.borrow_mut();
            if connection.owns_tunnel() && connection.active_uri() != Some(node.connection_uri()) {
                if node.automatic && !ping.is_sensitive() {
                    pending_connect.set(true);
                    return;
                }
                if let Err(error) = connection.switch(node) {
                    feedback.set_text(&error);
                }
            }
        }
    });
    let toggle = gio::SimpleAction::new("toggle", None);
    toggle.set_enabled(false);
    toggle.connect_activate({
        let connection = connection.clone();
        let select = select.clone();
        let nodes = nodes.clone();
        let ping = ping.clone();
        let pending_connect = pending_connect.clone();
        move |_, _| {
            if pending_connect.replace(false) { return; }
            let mut connection = connection.borrow_mut();
            if connection.owns_tunnel() {
                connection.stop();
            } else if let Some(node) = nodes.borrow().get(selected_index(&select)) {
                if node.automatic && !ping.is_sensitive() {
                    pending_connect.set(true);
                } else {
                    connection.start(node);
                }
            }
        }
    });
    window.add_action(&toggle);
    window.connect_close_request({
        let connection = connection.clone();
        let pending_connect = pending_connect.clone();
        move |_| {
            pending_connect.set(false);
            connection.borrow_mut().stop();
            glib::Propagation::Proceed
        }
    });

    let ui_window = window.downgrade();
    let mut traffic = data::Traffic::default();
    glib::timeout_add_local(Duration::from_millis(120), {
        let connect = connect.clone();
        let connection = connection.clone();
        let select = select.clone();
        let nodes = nodes.clone();
        let refresh = refresh.downgrade();
        let chosen = chosen.clone();
        let mut sampled_at = std::time::Instant::now();
        let mut rates = (false, String::from("0 Б/с"), String::from("0 Б/с"));
        move || {
            let (Some(window), Some(_)) = (ui_window.upgrade(), refresh.upgrade()) else {
                return glib::ControlFlow::Break;
            };
            if TERMINATING.load(Ordering::Relaxed) {
                window.close();
                return glib::ControlFlow::Break;
            }
            let mut connection = connection.borrow_mut();
            connection.poll();
            if sampled_at.elapsed() >= Duration::from_millis(500) {
                rates = traffic.sample();
                sampled_at = std::time::Instant::now();
            }
            let (heading, description) = connection.status(rates.0);
            status.set_text(tr(heading));
            note.set_text(&description);
            down.set_text(&rates.1);
            up.set_text(&rates.2);
            let owned = connection.owns_tunnel();
            if let Some(name) = connection.active_name() {
                chosen.set_text(&format!("{}: {name}", tr("Сервер")));
            }
            active_route.set_visible(connection.active_route().is_some());
            active_route.set_text(connection.active_route().unwrap_or_default());
            tray_enabled.set(owned);
            toggle.set_enabled(owned || !nodes.borrow().is_empty());
            connect.set_tooltip_text(Some(tr(if owned { "Отключить" } else { "Подключить" })));
            if owned { connect.add_css_class("active"); } else { connect.remove_css_class("active"); }
            let connected = connection.uptime().is_some() || !owned && rates.0;
            let (summary, hint) = if connected { ("Подключен", "Туннель активен") }
                else if owned { ("Подключение…", "Ожидание ответа через VPN") }
                else if heading == "Ошибка подключения" { ("Отключен", "Ошибка подключения") }
                else { ("Отключен", "Готов к работе") };
            sidebar_status.set_text(tr(summary));
            sidebar_hint.set_text(tr(hint));
            if connected { status_dot.add_css_class("online"); } else { status_dot.remove_css_class("online"); }
            if owned && !connected { status_dot.add_css_class("pending"); } else { status_dot.remove_css_class("pending"); }
            select.set_sensitive(!nodes.borrow().is_empty());
            glib::ControlFlow::Continue
        }
    });

    let update_status = left_label("", "muted");
    update_status.set_wrap(true);
    update_status.set_visible(false);
    let open_updates = gio::SimpleAction::new("updates", None);
    open_updates.connect_activate({
        let parent = window.downgrade();
        let connection = connection.clone();
        let status = update_status.downgrade();
        let update_notice = update_notice.downgrade();
        move |action, _| {
            let (Some(parent), Some(status), Some(update_notice)) =
                (parent.upgrade(), status.upgrade(), update_notice.upgrade()) else { return; };
            action.set_enabled(false);
            status.set_visible(true);
            status.set_text(tr("Проверка обновлений…"));
            let (action, parent_weak, connection, update_notice) =
                (action.downgrade(), parent.downgrade(), connection.clone(), update_notice.downgrade());
            updater::check(&parent, move |result| {
                let Some(action) = action.upgrade() else { return; };
                action.set_enabled(true);
                if let Some(notice) = update_notice.upgrade() {
                    if let Ok(info) = &result {
                        let available = info["available"] == true;
                        notice.set_visible(available);
                        if available {
                            notice.set_text(&format!("{} · {}", tr("Доступно новое обновление"), info["tag"].as_str().unwrap_or("")));
                        }
                    }
                }
                match result {
                    Ok(info) if info["available"] == true => {
                        status.set_visible(false);
                        if let Some(parent) = parent_weak.upgrade() {
                            updater::show(&parent, info, move || connection.borrow_mut().stop());
                        }
                    }
                    Ok(_) => status.set_text(tr("Установлена последняя версия")),
                    Err(error) => status.set_text(&format!("{}: {error}", tr("Не удалось проверить обновления"))),
                }
            });
        }
    });
    window.add_action(&open_updates);

    let update_notice = update_notice.downgrade();
    let startup_notice = update_notice.clone();
    let update_parent = window.downgrade();
    glib::timeout_add_local(Duration::from_secs(600), move || {
        let Some(parent) = update_parent.upgrade() else {
            return glib::ControlFlow::Break;
        };
        let notice_weak = update_notice.clone();
        updater::check(&parent, move |result| {
            if let Ok(info) = result {
                let available = info["available"] == true;
                if let Some(notice) = notice_weak.upgrade() {
                    notice.set_visible(available);
                    if available {
                        notice.set_text(&format!("{} · {}", tr("Доступно новое обновление"), info["tag"].as_str().unwrap_or("")));
                    }
                }
            }
        });
        glib::ControlFlow::Continue
    });

    let details = gio::SimpleAction::new("details", None);
    let profile = gtk::Box::new(gtk::Orientation::Vertical, 0);
    pages.add_named(&profile, Some("profile"));
    let session_changed: Rc<dyn Fn()> = Rc::new({
        let pages = pages.downgrade();
        let refresh = refresh.downgrade();
        let feed_refreshes = feed_refreshes.clone();
        let connection = connection.clone();
        let nodes = nodes.clone();
        let select = select.clone();
        let details = details.clone();
        let ping = ping.clone();
        let latency_labels = latency_labels.clone();
        let pending_connect = pending_connect.clone();
        move || {
            if let Some(pages) = pages.upgrade() {
                pages.set_visible_child_name("home");
                replace_feed_pages(&pages, &feed_refreshes);
            }
            connection.borrow_mut().stop();
            pending_connect.set(false);
            nodes.borrow_mut().clear();
            latency_labels.borrow_mut().clear();
            ping.set_sensitive(false);
            clear_server_rows(&select);
            details.set_enabled(false);
            if let Some(refresh) = refresh.upgrade() { refresh.emit_clicked(); }
            refresh_feeds(&feed_refreshes);
        }
    });
    let smoke = std::env::var("AETHER_PREVIEW_SMOKE");
    let session_ui = Rc::new(SessionUi {
        views: session_views.downgrade(),
        profile: profile.downgrade(),
        reset: session_changed,
        toasts: toasts.clone(),
    });
    let preview_client = smoke.as_deref().is_ok_and(|mode| mode != "auth");
    session_ui.render(preview_client);

    details.set_enabled(false);
    details.connect_activate({
        let parent = window.downgrade();
        let select = select.clone();
        let nodes = nodes.clone();
        let connection = connection.clone();
        move |_, _| {
            if let (Some(parent), Some(node)) = (parent.upgrade(), nodes.borrow().get(selected_index(&select))) {
                show_details(&parent, node, connection.borrow().uptime());
            }
        }
    });
    window.add_action(&details);
    let settings = preferences::page(&update_status, {
        let refresh = refresh.downgrade();
        move || {
            if let Some(refresh) = refresh.upgrade() { refresh.emit_clicked(); }
        }
    });
    let settings_scroll = gtk::ScrolledWindow::builder().child(&settings)
        .hscrollbar_policy(gtk::PolicyType::Never).build();
    pages.add_named(&settings_scroll, Some("settings"));
    refresh.connect_clicked({
        let select = select.clone();
        let toasts = toasts.clone();
        let chosen = chosen.clone();
        let nodes = nodes.clone();
        let connection = connection.clone();
        let updating_selection = updating_selection.clone();
        let auto_connect = auto_connect.clone();
        let ping = ping.clone();
        let pending_connect = pending_connect.clone();
        let latency_labels = latency_labels.clone();
        move |button| {
            let session = match data::Session::load() {
                Ok(session) => session,
                Err(error) => { feedback.set_text(&error); return; }
            };
            let launch_on_start = auto_connect.replace(false);
            let mut request = match session.subscription() {
                Ok(request) => request,
                Err(error) => { feedback.set_text(&error); return; }
            };
            feedback.set_text(tr("Загрузка подписки…"));
            button.set_sensitive(false);
            let button = button.downgrade();
            let (feedback, select, nodes, details) =
                (feedback.clone(), select.clone(), nodes.clone(), details.clone());
            let connection = connection.clone();
            let updating_selection = updating_selection.clone();
            let chosen = chosen.clone();
            let toasts = toasts.clone();
            let ping = ping.clone();
            let pending_connect = pending_connect.clone();
            let latency_labels = latency_labels.clone();
            glib::timeout_add_local(Duration::from_millis(40), move || {
                let Some(button) = button.upgrade() else { return glib::ControlFlow::Break; };
                let result = match request.poll() {
                    Ok(None) => return glib::ControlFlow::Continue,
                    Ok(Some(response)) => preferences::Preferences::load().and_then(|prefs| {
                        data::nodes(&response, prefs.grouped_nodes).map(|nodes| (nodes, prefs.grouped_nodes, prefs.auto_connect, data::subscription_days(&response)))
                    }),
                    Err(error) => Err(error),
                };
                let current = data::Session::load().ok().and_then(|value| value.account);
                if current != session.account {
                    button.set_sensitive(true);
                    button.emit_clicked();
                    return glib::ControlFlow::Break;
                }
                match result {
                    Ok((mut items, grouped, should_connect, days)) => {
                        let index = {
                            let connection = connection.borrow();
                            let current = nodes.borrow();
                            if let Some(uri) = connection.active_uri() {
                                data::active_index(&items, connection.active_name().unwrap_or_default(), uri, grouped)
                            } else {
                                let previous = current.get(selected_index(&select));
                                let name = previous.map_or(session.selected.as_str(), |node| node.name.as_str());
                                previous.and_then(|previous| items.iter().position(|node| node.connection_uri() == previous.connection_uri()))
                                    .or_else(|| items.iter().position(|node| node.name == name))
                                    .or(Some(0))
                            }
                        };
                        if let (Some(index), Some(uri)) = (index, connection.borrow().active_uri()) {
                            let node = &mut items[index];
                            if let Some(profile) = node.candidates.iter()
                                .find(|candidate| data::profile_identity(candidate) == uri).cloned()
                            {
                                node.set_profile(&profile);
                            }
                        }
                        updating_selection.set(true);
                        clear_server_rows(&select);
                        *latency_labels.borrow_mut() = items.iter().map(|node| {
                            let (row, latency, protocol) = server_row(node);
                            select.append(&row);
                            (latency, protocol)
                        }).collect();
                        select.select_row(index.and_then(|index| select.row_at_index(index as i32)).as_ref());
                        select.set_sensitive(true);
                        details.set_enabled(true);
                        if std::env::var_os("AETHER_PREVIEW_SMOKE").is_none() {
                            logs::write("SUB", &format!("Подписка обновлена, записей: {}", items.len()));
                        }
                        if let Some(index) = index {
                            chosen.set_text(&format!("{}: {}", tr("Сервер"), data::display_name(&items[index].name)));
                        }
                        *nodes.borrow_mut() = items;
                        updating_selection.set(false);
                        if let Some(days) = days {
                            if session.days != Some(days) {
                                let _ = data::save_settings(serde_json::json!({"subExpireDays": days}));
                            }
                        }
                        feedback.set_text("");
                        toasts.push(tr("Список серверов обновился"), 5);
                        ping.set_sensitive(true);
                        ping.emit_clicked();
                        if launch_on_start && should_connect && aether_core::vpn::active_tunnel().is_none() {
                            if let Some(index) = index {
                                let nodes = nodes.borrow();
                                if nodes[index].automatic {
                                    pending_connect.set(true);
                                } else {
                                    connection.borrow_mut().start(&nodes[index]);
                                }
                            }
                        }
                    }
                    Err(error) => feedback.set_text(&error),
                }
                button.set_sensitive(true);
                glib::ControlFlow::Break
            });
        }
    });
    refresh_group.register(&refresh);

    let open_logs = gio::SimpleAction::new("logs", None);
    let logs = logs::page(toasts.clone());
    pages.add_named(&logs.widget, Some("logs"));
    open_logs.connect_activate({
        let pages = pages.downgrade();
        move |_, _| {
            if let Some(pages) = pages.upgrade() { pages.set_visible_child_name("logs"); }
        }
    });
    window.add_action(&open_logs);
    let quit = gio::SimpleAction::new("quit", None);
    quit.connect_activate({
        let app = app.clone();
        move |_, _| app.quit()
    });
    window.add_action(&quit);
    app.set_accels_for_action("win.quit", &["<Control>q"]);
    app.set_accels_for_action("win.logs", &["<Control>l"]);
    app.set_accels_for_action("win.toggle", &["<Control>Return"]);
    window.present();

    if std::env::var_os("AETHER_PREVIEW_SMOKE").is_none() {
        let parent = window.downgrade();
        let connection = connection.clone();
        let update_notice = startup_notice;
        glib::idle_add_local_once(move || {
            let Some(parent) = parent.upgrade() else { return; };
            let parent_weak = parent.downgrade();
            let notice_weak = update_notice.clone();
            updater::check(&parent, move |result| {
                if let Ok(info) = result {
                    if info["available"] == true {
                        if let Some(notice) = notice_weak.upgrade() {
                            notice.set_text(&format!("{} · {}", tr("Доступно новое обновление"), info["tag"].as_str().unwrap_or("")));
                            notice.set_visible(true);
                        }
                        if let Some(parent) = parent_weak.upgrade() {
                            updater::show(&parent, info, move || connection.borrow_mut().stop());
                        }
                    }
                }
            });
        });
    }

    match std::env::var("AETHER_PREVIEW_SMOKE").as_deref() {
        Ok(mode @ ("nodes" | "guard")) => {
            let guard = mode == "guard";
            refresh.emit_clicked();
            let app = app.clone();
            let started = std::time::Instant::now();
            glib::timeout_add_local(Duration::from_millis(100), move || {
                if select.is_sensitive() && !nodes.borrow().is_empty() && (guard || ping.is_sensitive()) {
                    if guard {
                        assert!(aether_core::vpn::active_tunnel().is_some(), "Для проверки нужен активный внешний TUN");
                        let mut connection = connection.borrow_mut();
                        connection.start(&nodes.borrow()[0]);
                        assert!(!connection.owns_tunnel());
                        assert!(connection.status(true).1.contains("Сначала отключи VPN"));
                        println!("GTK4: второй TUN не запущен, текущий VPN не затронут");
                    } else {
                        let results: Vec<_> = latency_labels.borrow().iter().map(|(latency, protocol)| (protocol.text(), latency.text())).collect();
                        println!("GTK4: замеры HTTPS — {results:?}");
                    }
                    app.quit();
                    return glib::ControlFlow::Break;
                }
                if started.elapsed() > Duration::from_secs(60) {
                    eprintln!("Список узлов не появился");
                    std::process::exit(1);
                }
                glib::ControlFlow::Continue
            });
        }
        Ok("views") => {
            for (button, page) in [
                (&news_button, "news"), (&support_button, "support"),
                (&settings_button, "settings"), (&account_button, "profile"),
                (&home, "home"), (&servers, "servers"),
            ] {
                button.emit_clicked();
                assert_eq!(pages.visible_child_name().as_deref(), Some(page));
                assert!(button.has_css_class("selected"));
                assert_eq!(app.windows().len(), 1);
            }
            open_logs.activate(None);
            assert_eq!(pages.visible_child_name().as_deref(), Some("logs"));
            assert_eq!(app.windows().len(), 1);
            settings_button.emit_clicked();
            open_updates.activate(None);
            assert_eq!(app.windows().len(), 1);
            let app = app.clone();
            glib::idle_add_local_once(move || {
                assert_eq!(app.windows().len(), 1);
                assert_eq!(update_status.text().as_str(), tr("Установлена последняя версия"));
                println!("GTK4: все разделы открыты, проверка обновлений осталась в настройках");
                app.quit();
            });
        }
        Ok("settings") => {
            let fixture = std::env::var_os("XDG_CONFIG_HOME").expect("изолированный каталог настроек");
            assert!(std::path::Path::new(&fixture).starts_with("/tmp"));
            settings_button.emit_clicked();
            assert_eq!(pages.visible_child_name().as_deref(), Some("settings"));
            let layout = &settings;
            let switch = layout.first_child().and_then(|title| title.next_sibling()).and_then(|row| row.last_child())
                .and_then(|widget| widget.downcast::<gtk::Switch>().ok()).expect("переключатель LAN");
            let expected = !switch.is_active();
            switch.set_active(expected);
            let save = layout.last_child().and_then(|feedback| feedback.prev_sibling())
                .and_then(|widget| widget.downcast::<gtk::Button>().ok()).expect("кнопка сохранения");
            save.emit_clicked();
            assert_eq!(preferences::Preferences::load().unwrap().bypass_lan, expected);
            println!("GTK4: окно настроек открыто, настройка LAN сохранена");
            let app = app.clone();
            glib::idle_add_local_once(move || app.quit());
        }
        Ok("toasts") => {
            let notices = overlay.last_child().and_downcast::<gtk::Label>().unwrap();
            toasts.replace("Успешный вход в аккаунт", 3);
            toasts.push("Список серверов обновился", 5);
            assert_eq!(notices.text().as_str(), "Успешный вход в аккаунт");
            let check = notices.clone();
            glib::timeout_add_local_once(Duration::from_millis(3200), move || {
                assert_eq!(check.text().as_str(), "Список серверов обновился");
                assert!(check.is_visible());
            });
            let app = app.clone();
            glib::timeout_add_local_once(Duration::from_millis(8300), move || {
                assert!(!notices.is_visible());
                toasts.replace("Вы вышли из аккаунта", 5);
                assert!(notices.is_visible());
                glib::timeout_add_local_once(Duration::from_millis(5200), move || {
                    assert!(!notices.is_visible());
                    println!("GTK4: уведомления показываются 3, 5 и 5 секунд и исчезают");
                    app.quit();
                });
            });
        }
        Ok("power-shape") => {
            window.set_default_size(1100, 850);
            let app = app.clone();
            glib::timeout_add_local_once(Duration::from_millis(250), move || {
                for (name, width, height) in [
                    ("кнопка", connect.width(), connect.height()),
                    ("кольцо", ring.width(), ring.height()),
                ] {
                    assert!(width > 0 && width == height, "{name}: {width}×{height}");
                    println!("GTK4: {name} {width}×{height}");
                }
                app.quit();
            });
        }
        Ok("auth") => {
            assert_eq!(session_views.visible_child_name().as_deref(), Some("auth"));
            assert!(!sidebar.is_mapped());
            assert_eq!(app.windows().len(), 1);
            let auth = session_views.visible_child().and_downcast::<gtk::ScrolledWindow>().unwrap();
            let center = auth.child().and_downcast::<gtk::Viewport>().unwrap().child().unwrap();
            let form = center.last_child().unwrap();
            let tabs = form.first_child().unwrap();
            let login = tabs.first_child().and_downcast::<gtk::ToggleButton>().unwrap();
            let register = login.next_sibling().and_downcast::<gtk::ToggleButton>().unwrap();
            let link = register.next_sibling().and_downcast::<gtk::ToggleButton>().unwrap();
            let submit = form.last_child().unwrap().prev_sibling().and_downcast::<gtk::Button>().unwrap();
            for (tab, text) in [(&register, "Зарегистрироваться"), (&link, "Активировать подписку"), (&login, "Войти")] {
                tab.set_active(true);
                assert_eq!(submit.label().as_deref(), Some(tr(text)));
            }
            let badge = center.first_child().unwrap();
            let title = badge.next_sibling().unwrap();
            let app = app.clone();
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                let badge = badge.compute_bounds(&center).unwrap();
                let title = title.compute_bounds(&center).unwrap();
                let gap = title.y() - badge.y() - badge.height();
                assert!((badge.width() - 76.0).abs() <= 2.0, "ширина: {}", badge.width());
                assert_eq!(badge.width(), badge.height());
                assert!((10.0..=14.0).contains(&gap), "отступ: {gap}");
                println!("GTK4: круг {}×{}, отступ до заголовка {gap}px", badge.width(), badge.height());
                app.quit();
            });
        }
        Ok(mode @ ("payment" | "trial-dialog")) => {
            account_button.emit_clicked();
            let content = profile.first_child().expect("profile content");
            let center = content.last_child().expect("profile center");
            let form = center.first_child().expect("profile card");
            let actions = form.last_child().and_then(|feedback| feedback.prev_sibling()).expect("profile actions");
            let renew = actions.first_child().and_then(|widget| widget.downcast::<gtk::Button>().ok()).expect("renew button");
            renew.emit_clicked();
            let title = if mode == "trial-dialog" { "Бесплатный период на 7 дней" } else { "Оплата подписки Aether" };
            let dialog = app.windows().into_iter().find(|window| {
                window.title().as_deref() == Some(tr(title)) && window.is_visible()
            }).expect("renewal dialog");
            let app = app.clone();
            glib::timeout_add_local_once(Duration::from_millis(300), move || {
                if title == "Бесплатный период на 7 дней" {
                    assert!(!dialog.is_resizable());
                    assert!(dialog.width() <= 420 && dialog.height() <= 250);
                    println!("GTK4: диалог триала {}×{}", dialog.width(), dialog.height());
                } else {
                    println!("GTK4: диалог оплаты открыт из профиля");
                }
                app.quit();
            });
        }
        Ok("account") => {
            account_button.emit_clicked();
            assert_eq!(pages.visible_child_name().as_deref(), Some("profile"));
            assert_eq!(app.windows().len(), 1);
            println!("GTK4: профиль открыт в главном окне");
            let app = app.clone();
            glib::idle_add_local_once(move || app.quit());
        }
        Ok(_) => {
            pages.set_visible_child_name("logs");
            logs::check_copy(app, &logs, &display);
        }
        Err(_) => {
            refresh_group.refresh_all();
            refresh_feeds(&feed_refreshes);
        },
    }
}

fn show_details(parent: &gtk::ApplicationWindow, node: &data::NodeDetails, uptime: Option<String>) {
    let window = gtk::Window::builder().title(tr("Сведения об узле")).transient_for(parent)
        .application(&parent.application().expect("GTK application"))
        .destroy_with_parent(true).modal(true).default_width(430).build();
    window.add_css_class("aether");
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 10);
    layout.set_margin_top(20);
    layout.set_margin_bottom(20);
    layout.set_margin_start(20);
    layout.set_margin_end(20);
    for (caption, value) in [
        ("Узел", node.name.as_str()), ("Адрес", node.endpoint.as_str()),
        ("Протокол", node.protocol.as_str()), ("SNI / Хост", node.host.as_deref().unwrap_or("—")),
        ("Время подключения", uptime.as_deref().unwrap_or("—")),
    ] {
        let heading = label(tr(caption), "muted");
        heading.set_xalign(0.0);
        let value = label(value, "heading");
        value.set_xalign(0.0);
        value.set_wrap(true);
        value.set_selectable(true);
        layout.append(&heading);
        layout.append(&value);
    }
    window.set_child(Some(&layout));
    window.present();
}
