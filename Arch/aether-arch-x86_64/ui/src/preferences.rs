use crate::locale::tr;
use gtk::prelude::*;
use serde_json::{json, Value};

use crate::data::{load_settings, save_settings};

#[derive(Clone)]
pub struct Preferences {
    pub bypass_lan: bool,
    pub bypass_ru: bool,
    pub auto_connect: bool,
    pub grouped_nodes: bool,
}

impl Preferences {
    pub fn load() -> Result<Self, String> { Ok(Self::from_settings(&load_settings()?)) }

    fn from_settings(settings: &Value) -> Self {
        Self {
            bypass_lan: settings["bypassLan"].as_bool().unwrap_or(true),
            bypass_ru: settings["bypassRu"].as_bool().unwrap_or(true),
            auto_connect: settings["autoConnect"].as_bool().unwrap_or(false),
            grouped_nodes: settings["gtkGroupedNodes"].as_bool().unwrap_or(false),
        }
    }

    fn changes(&self) -> Value {
        json!({
            "bypassLan": self.bypass_lan,
            "bypassRu": self.bypass_ru,
            "autoConnect": self.auto_connect,
            "gtkGroupedNodes": self.grouped_nodes,
        })
    }
}

pub fn page(update_status: &gtk::Label, on_saved: impl Fn() + 'static) -> gtk::Box {
    let layout = gtk::Box::new(gtk::Orientation::Vertical, 12);
    layout.set_margin_top(24);
    layout.set_margin_bottom(20);
    layout.set_margin_start(20);
    layout.set_margin_end(20);
    layout.append(&crate::left_label(tr("Настройки приложения"), "status"));
    let feedback = gtk::Label::new(None);
    feedback.add_css_class("muted");
    feedback.set_wrap(true);
    feedback.set_xalign(0.0);
    let preferences = match Preferences::load() {
        Ok(preferences) => preferences,
        Err(error) => {
            feedback.set_text(&error);
            layout.append(&feedback);
            return layout;
        }
    };

    let lan = option(&layout, "Локальная сеть без VPN", preferences.bypass_lan);
    let ru = option(&layout, "Российские ресурсы напрямую", preferences.bypass_ru);
    let auto = option(&layout, "Подключаться при запуске", preferences.auto_connect);
    let grouped = option(&layout, "Группировать серверы по странам", preferences.grouped_nodes);
    let routes = gtk::Label::new(Some(tr("Маршруты применятся при следующем подключении.")));
    routes.add_css_class("muted");
    routes.set_xalign(0.0);
    routes.set_wrap(true);
    layout.append(&routes);

    let save = gtk::Button::with_label(tr("Сохранить"));
    save.add_css_class("connect");
    for (title, action) in [("Логи работы приложения", "win.logs"), ("Обновление приложения", "win.updates")] {
        let button = gtk::Button::with_label(tr(title));
        button.add_css_class("control");
        button.set_action_name(Some(action));
        layout.append(&button);
    }
    layout.append(update_status);
    layout.append(&save);
    layout.append(&feedback);
    save.connect_clicked(move |_| {
            let next = Preferences {
                bypass_lan: lan.is_active(), bypass_ru: ru.is_active(),
                auto_connect: auto.is_active(), grouped_nodes: grouped.is_active(),
            };
            match save_settings(next.changes()) {
                Ok(()) => {
                    on_saved();
                    feedback.set_text(tr("Настройки сохранены"));
                }
                Err(error) => feedback.set_text(&error),
            }
    });
    layout
}

fn option(layout: &gtk::Box, text: &str, active: bool) -> gtk::Switch {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    row.add_css_class("metric");
    let caption = gtk::Label::new(Some(tr(text)));
    caption.set_xalign(0.0);
    caption.set_hexpand(true);
    caption.set_wrap(true);
    let switch = gtk::Switch::builder().active(active).valign(gtk::Align::Center).build();
    caption.set_mnemonic_widget(Some(&switch));
    row.append(&caption);
    row.append(&switch);
    layout.append(&row);
    switch
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_old_preferences_and_only_patches_supported_fields() {
        let preferences = Preferences::from_settings(&json!({
            "bypassLan": false, "autoConnect": true, "killSwitch": true,
            "dnsProvider": "Системный", "userToken": "fixture",
        }));
        assert_eq!(preferences.changes(), json!({
            "bypassLan": false, "bypassRu": true, "autoConnect": true, "gtkGroupedNodes": false,
        }));
    }
}
