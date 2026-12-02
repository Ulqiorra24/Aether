use crate::locale::tr;
use gtk::{glib, prelude::*};
use std::{fs, io::{Read, Seek, SeekFrom}, path::PathBuf, time::Duration};

const CATEGORIES: [&str; 6] = ["Основной", "Ядро", "Туннель", "Подписки", "Службы", "Уведомления"];
const SAMPLE: [&str; 3] = ["Aether запущен", "Конфигурация Xray проверена", "HTTPS-проверка через SOCKS: HTTP 200"];

pub fn write(category: &str, message: &str) {
    let Some(runtime) = runtime() else { return; };
    let timestamp = glib::DateTime::now_local().ok()
        .and_then(|time| time.format("%Y-%m-%dT%H:%M:%S%z").ok());
    let _ = aether_core::diagnostics::append(
        &runtime, timestamp.as_deref().unwrap_or_default(), &format!("[{category}] {message}"),
    );
}

fn runtime() -> Option<PathBuf> {
    std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).filter(|path| path.is_absolute())
}

fn recent(category: usize) -> String {
    if std::env::var_os("AETHER_PREVIEW_SMOKE").is_some() {
        return SAMPLE.get(category).unwrap_or(&"").to_string();
    }
    let Some(path) = runtime().map(|p| p.join("aether/connection-diagnostics.log")) else { return String::new(); };
    let Ok(file) = fs::File::open(path) else { return String::new(); };
    let mut file = file;
    let start = file.metadata().map_or(0, |meta| meta.len().saturating_sub(256 * 1024));
    if file.seek(SeekFrom::Start(start)).is_err() { return String::new(); }
    let mut bytes = Vec::new();
    let _ = file.take(256 * 1024).read_to_end(&mut bytes);
    let text = String::from_utf8_lossy(&bytes);
    let lines = text.lines().skip(usize::from(start > 0)).filter(|line| match category {
        1 => line.contains("[XRAY]") || line.contains("[CORE "),
        2 => line.contains("[TUN]") || line.contains("HTTPS probe") || line.contains("Endpoint resolved"),
        3 => line.contains("[SUB]"),
        4 => line.contains("[SVC]") || line.contains("[UPDATE]"),
        5 => line.contains("[PUSH]"),
        _ => !["[XRAY]", "[CORE ", "[TUN]", "[SUB]", "[SVC]", "[UPDATE]", "[PUSH]"]
            .iter().any(|tag| line.contains(tag)),
    });
    lines.collect::<Vec<_>>().join("\n")
}

pub struct LogPage {
    pub widget: gtk::Box,
    pub tabs: gtk::DropDown,
    pub copy: gtk::Button,
}

pub fn page(toasts: std::rc::Rc<crate::toast::Toasts>) -> LogPage {
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 12);
    layout.set_margin_top(16);
    layout.set_margin_bottom(16);
    layout.set_margin_start(16);
    layout.set_margin_end(16);
    layout.append(&crate::left_label(tr("Логи"), "status"));

    let controls = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let tabs = gtk::DropDown::from_strings(&CATEGORIES.map(tr));
    tabs.set_hexpand(true);
    let copy = gtk::Button::with_label(tr("Скопировать лог"));
    copy.add_css_class("control");
    controls.append(&tabs);
    controls.append(&copy);
    layout.append(&controls);

    let text = gtk::TextView::builder().editable(false).monospace(true)
        .wrap_mode(gtk::WrapMode::WordChar).top_margin(12).left_margin(12)
        .right_margin(12).bottom_margin(12).build();
    let buffer = text.buffer();
    let scroll = gtk::ScrolledWindow::builder().child(&text).vexpand(true).build();
    scroll.add_css_class("console");
    layout.append(&scroll);

    let refresh = {
        let (tabs, buffer, copy) = (tabs.downgrade(), buffer.downgrade(), copy.downgrade());
        move |selecting: bool| {
            let (Some(tabs), Some(buffer), Some(copy)) = (tabs.upgrade(), buffer.upgrade(), copy.upgrade()) else { return; };
            if buffer.has_selection() && !selecting { return; }
            let content = recent(tabs.selected() as usize);
            copy.set_sensitive(!content.is_empty());
            let content = if content.is_empty() { tr("Пока нет записей") } else { content.as_str() };
            if buffer.text(&buffer.start_iter(), &buffer.end_iter(), false) != content {
                buffer.set_text(content);
            }
        }
    };
    refresh(true);
    tabs.connect_selected_notify({
        let refresh = refresh.clone();
        move |_| refresh(true)
    });
    copy.connect_clicked(move |button| {
        let content = buffer.text(&buffer.start_iter(), &buffer.end_iter(), false);
        button.clipboard().set_text(&content);
        toasts.push(tr("Лог скопирован"), 3);
    });
    let weak = layout.downgrade();
    glib::timeout_add_local(Duration::from_secs(1), move || {
        let Some(window) = weak.upgrade() else { return glib::ControlFlow::Break; };
        if window.is_mapped() { refresh(false); }
        glib::ControlFlow::Continue
    });
    LogPage { widget: layout, tabs, copy }
}

pub fn check_copy(app: &gtk::Application, logs: &LogPage, display: &gtk::gdk::Display) {
    assert!(logs.widget.is_mapped());
    logs.tabs.set_selected(2);
    logs.copy.emit_clicked();
    let callback_app = app.clone();
    display.clipboard().read_text_async(None::<&gtk::gio::Cancellable>, move |text| {
        if !text.ok().flatten().is_some_and(|text| text.as_str() == SAMPLE[2]) {
            eprintln!("В буфере обмена оказался другой текст");
            std::process::exit(1);
        }
        println!("GTK4: главное окно, страница логов и буфер обмена проверены");
        callback_app.quit();
    });
    glib::timeout_add_local_once(Duration::from_secs(3), || {
        eprintln!("Проверка буфера обмена не завершилась");
        std::process::exit(1);
    });
}
