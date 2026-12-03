use crate::locale::tr;
use aether_core::{http::Request, update::Task};
use gtk::{glib, prelude::*};
use serde_json::{json, Value};
use std::{cell::RefCell, fs, os::unix::fs::DirBuilderExt, path::{Path, PathBuf}, rc::Rc, time::{Duration, SystemTime, UNIX_EPOCH}};

use crate::{net, VERSION};

struct Work(PathBuf);
impl Work {
    fn create() -> std::io::Result<Self> {
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let path = std::env::temp_dir().join(format!("aether-update-{}-{stamp}", std::process::id()));
        fs::DirBuilder::new().mode(0o700).create(&path)?;
        Ok(Self(path))
    }
}
impl Drop for Work {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

pub fn check(parent: &gtk::ApplicationWindow, finished: impl FnOnce(Result<Value, String>) + 'static) {
    if std::env::var("AETHER_PREVIEW_SMOKE").as_deref() == Ok("views") {
        glib::idle_add_local_once(move || finished(Ok(json!({"available": false}))));
        return;
    }
    task(parent.upcast_ref(), json!({"stage":"check","current":VERSION.trim()}), finished);
}

pub fn show(parent: &gtk::ApplicationWindow, info: Value, before_install: impl Fn() + 'static) {
    let app = parent.application().unwrap();
    let dialog = gtk::Window::builder().application(&app).title(tr("Обновления"))
        .transient_for(parent).destroy_with_parent(true).modal(true).default_width(540).build();
    dialog.add_css_class("aether");
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 12);
    layout.set_margin_top(18);
    layout.set_margin_bottom(18);
    layout.set_margin_start(18);
    layout.set_margin_end(18);
    dialog.set_child(Some(&layout));
    let tag = info["tag"].as_str().unwrap_or_default();
    let feedback = gtk::Label::new(Some(&format!("Доступна версия {tag}")));
    feedback.set_wrap(true);
    feedback.set_xalign(0.0);
    layout.append(&feedback);
    let managed_marker = Path::new("/usr/share/aether/package-managed");
    let package_deb = managed_marker.is_file() && (Path::new("/var/lib/dpkg/info/aether.list").is_file()
        || fs::read_to_string(managed_marker).is_ok_and(|s| s.trim() == "deb"));
    let appimage = std::env::var_os("APPIMAGE").is_some();
    let release_page_only = appimage || (managed_marker.is_file() && !package_deb);
    if release_page_only {
        feedback.set_text(&format!(
            "Доступна версия {tag}. Скачайте обновлённое приложение со страницы релизов."
        ));
    } else if package_deb {
        feedback.set_text(&format!("Доступна версия {tag}. {}", tr("Нажмите «Скачать и обновить», чтобы установить её поверх текущей.")));
    }
    let notes = gtk::TextView::builder().editable(false).wrap_mode(gtk::WrapMode::WordChar)
        .top_margin(10).left_margin(10).right_margin(10).bottom_margin(10).build();
    let scroll = gtk::ScrolledWindow::builder().child(&notes).min_content_height(130).build();
    scroll.add_css_class("console");
    let release_notes = info["notes"].as_str().unwrap_or_default();
    notes.buffer().set_text(release_notes);
    scroll.set_visible(!release_notes.is_empty());
    layout.append(&scroll);
    let gauge = gtk::ProgressBar::new();
    gauge.set_visible(false);
    layout.append(&gauge);

    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    let install = gtk::Button::with_label(tr("Скачать и обновить"));
    install.add_css_class("connect");
    install.set_sensitive(info["url"].as_str().is_some_and(|url| !url.is_empty()));
    install.set_visible(!release_page_only);
    let cancel = gtk::Button::with_label(tr("Отменить скачивание"));
    cancel.add_css_class("control");
    cancel.set_visible(false);
    actions.append(&install);
    if release_page_only {
        let releases = gtk::LinkButton::with_label(
            "https://github.com/Ulqiorra24/Aether/releases/latest",
            tr("Открыть страницу релиза"),
        );
        actions.append(&releases);
    }
    actions.append(&cancel);
    layout.append(&actions);

    let release = info["url"].as_str().filter(|url| !url.is_empty()).map(str::to_owned);
    let release_version = info["tag"].as_str().unwrap_or_default().to_owned();
    let download = Rc::new(RefCell::new(None::<glib::SourceId>));
    let before_install: Rc<dyn Fn()> = Rc::new(before_install);
    cancel.connect_clicked({
        let (download, gauge, feedback, install) =
            (download.clone(), gauge.clone(), feedback.clone(), install.downgrade());
        move |cancel| {
            if let Some(source) = download.borrow_mut().take() { source.remove(); }
            cancel.set_visible(false);
            gauge.set_visible(false);
            feedback.set_text(tr("Скачивание отменено"));
            if let Some(install) = install.upgrade() { install.set_sensitive(true); }
        }
    });

    install.connect_clicked({
        let (dialog, feedback, gauge, cancel) =
            (dialog.downgrade(), feedback.clone(), gauge.clone(), cancel.clone());
        let download = download.clone();
        move |install| {
            let Some(dialog) = dialog.upgrade() else { return; };
            let Some(url) = release.as_deref() else { return; };
            let work = match Work::create() {
                Ok(work) => Rc::new(work),
                Err(error) => { feedback.set_text(&error.to_string()); return; }
            };
            let archive = work.0.join(if package_deb { "update.deb" } else { "update.tar.gz" });
            let request = match Request::start(&json!({
                "url": url, "downloadPath": archive, "followRedirects": true, "timeoutMs": 180000,
                "headers": {"User-Agent": "Aether-Linux-Updater"},
            })) {
                Ok(request) => request,
                Err(error) => { feedback.set_text(&error); return; }
            };
            feedback.set_text(tr("Скачивание обновления…"));
            gauge.set_fraction(0.0);
            gauge.set_visible(true);
            cancel.set_visible(true);
            install.set_sensitive(false);
            let (download, feedback, cancel, install, gauge) =
                (download.clone(), feedback.clone(), cancel.clone(), install.downgrade(), gauge.clone());
            let (dialog_weak, app_weak, before_install) = (dialog.downgrade(), app.downgrade(), before_install.clone());
            let release_version = release_version.clone();
            let id = net::poll(&dialog, request, {
                let gauge = gauge.clone();
                move |status| {
                    let received = status["received"].as_u64().unwrap_or(0);
                    let total = status["total"].as_u64().unwrap_or(0);
                    if total > 0 { gauge.set_fraction((received as f64 / total as f64).min(1.0)); }
                    else { gauge.pulse(); }
                }
            }, {
                let download = download.clone();
                move |result| {
                    download.borrow_mut().take();
                    cancel.set_visible(false);
                    gauge.set_visible(false);
                    let Some(dialog) = dialog_weak.upgrade() else { return; };
                    let on_done = move |result: Result<Value, String>| match result {
                        Ok(_) => {
                            let binary = "/opt/aether/bin/aether";
                            let restart = std::process::Command::new("/bin/sh")
                                .args(["-c", "sleep 1; exec \"$1\"", "aether-restart", binary]).spawn();
                            if restart.is_ok() {
                                if let Some(app) = app_weak.upgrade() { app.quit(); }
                            } else {
                                feedback.set_text(tr("Обновление установлено. Открой Aether из меню."));
                            }
                        }
                        Err(error) => {
                            feedback.set_text(&error);
                            if let Some(install) = install.upgrade() { install.set_sensitive(true); }
                        }
                    };
                    match result {
                        Ok(value) if value["downloaded"] == true => {
                            if package_deb {
                                before_install();
                                let version = release_version.clone();
                                task(&dialog, json!({"stage":"install-deb","package":archive,"version":version}), move |result| {
                                    let _work = work;
                                    on_done(result.and_then(|value| {
                                        if value["ok"] == true { Ok(value) }
                                        else if matches!(value["code"].as_i64(), Some(126 | 127)) { Err("Установка отменена".into()) }
                                        else { Err(format!("Ошибка установки: {}", value["details"].as_str().unwrap_or_default())) }
                                    }));
                                });
                            } else {
                                advance(&dialog, work, archive, before_install, on_done);
                            }
                        }
                        Ok(value) => on_done(Err(value["error"].as_str().filter(|text| !text.is_empty())
                            .unwrap_or("Не удалось скачать архив").to_owned())),
                        Err(error) => on_done(Err(error)),
                    }
                }
            });
            *download.borrow_mut() = Some(id);
        }
    });
    dialog.connect_close_request(move |_| {
        if let Some(id) = download.borrow_mut().take() { id.remove(); }
        glib::Propagation::Proceed
    });
    dialog.present();
}

fn task(owner: &gtk::Window, input: Value, finished: impl FnOnce(Result<Value, String>) + 'static) {
    let worker = Task::start(input);
    let owner = owner.downgrade();
    let mut finished = Some(finished);
    glib::timeout_add_local(Duration::from_millis(100), move || {
        if owner.upgrade().is_none() { return glib::ControlFlow::Break; }
        let result = match worker.poll() {
            Ok(None) => return glib::ControlFlow::Continue,
            Ok(Some(value)) => Ok(value),
            Err(error) => Err(error),
        };
        finished.take().unwrap()(result);
        glib::ControlFlow::Break
    });
}

fn advance(
    owner: &gtk::Window, work: Rc<Work>, archive: PathBuf, before_install: Rc<dyn Fn()>,
    finished: impl FnOnce(Result<Value, String>) + 'static,
) {
    let weak = owner.downgrade();
    owner.set_deletable(false);
    owner.set_title(Some(tr("Распаковка обновления…")));
    task(owner, json!({"stage":"extract","archive":archive,"destination":work.0.join("package")}), move |result| {
        let Some(owner) = weak.upgrade() else { return; };
        let value = match result {
            Ok(value) => value,
            Err(error) => { owner.set_deletable(true); finished(Err(error)); return; }
        };
        let root = value["root"].clone();
        let install = {
            let weak = owner.downgrade();
            let root = root.clone();
            move |result: Result<Value, String>| {
                let Some(owner) = weak.upgrade() else { return; };
                if let Err(error) = result { owner.set_deletable(true); finished(Err(error)); return; }
                before_install();
                owner.set_title(Some(tr("Подтверждение установки…")));
                let weak = owner.downgrade();
                task(&owner, json!({"stage":"install","root": root}), move |result| {
                    let _work = work;
                    if let Some(owner) = weak.upgrade() { owner.set_deletable(true); owner.set_title(Some(tr("Обновления"))); }
                    finished(result.and_then(|value| {
                        if value["ok"] == true { Ok(value) }
                        else if matches!(value["code"].as_i64(), Some(126 | 127)) { Err("Установка отменена".into()) }
                        else { Err(format!("Ошибка установки: {}", value["details"].as_str().unwrap_or_default())) }
                    }));
                });
            }
        };
        if value["needsBuild"] == true {
            owner.set_title(Some(tr("Сборка обновления…")));
            task(&owner, json!({"stage":"build","root":root}), install);
        }
        else { install(Ok(Value::Null)); }
    });
}
