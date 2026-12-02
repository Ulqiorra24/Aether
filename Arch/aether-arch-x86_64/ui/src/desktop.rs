use gtk::{gdk, gio, glib, prelude::*};
use std::{cell::Cell, collections::HashMap, fs, path::PathBuf, rc::Rc, time::Duration};

const ITEM: &str = r#"<node><interface name='org.kde.StatusNotifierItem'>
<method name='Activate'><arg type='i' direction='in'/><arg type='i' direction='in'/></method>
<method name='SecondaryActivate'><arg type='i' direction='in'/><arg type='i' direction='in'/></method>
<method name='ContextMenu'><arg type='i' direction='in'/><arg type='i' direction='in'/></method>
<method name='Scroll'><arg type='i' direction='in'/><arg type='s' direction='in'/></method>
<property name='Category' type='s' access='read'/><property name='Id' type='s' access='read'/>
<property name='Title' type='s' access='read'/><property name='Status' type='s' access='read'/>
<property name='IconName' type='s' access='read'/><property name='IconPixmap' type='a(iiay)' access='read'/>
<property name='ItemIsMenu' type='b' access='read'/><property name='Menu' type='o' access='read'/>
<property name='WindowId' type='u' access='read'/>
</interface></node>"#;

const MENU: &str = r#"<node><interface name='com.canonical.dbusmenu'>
<method name='GetLayout'><arg type='i' direction='in'/><arg type='i' direction='in'/><arg type='as' direction='in'/><arg type='u' direction='out'/><arg type='(ia{sv}av)' direction='out'/></method>
<method name='GetGroupProperties'><arg type='ai' direction='in'/><arg type='as' direction='in'/><arg type='a(ia{sv})' direction='out'/></method>
<method name='GetProperty'><arg type='i' direction='in'/><arg type='s' direction='in'/><arg type='v' direction='out'/></method>
<method name='Event'><arg type='i' direction='in'/><arg type='s' direction='in'/><arg type='v' direction='in'/><arg type='u' direction='in'/></method>
<method name='EventGroup'><arg type='a(isvu)' direction='in'/><arg type='a(is)' direction='out'/></method>
<method name='AboutToShow'><arg type='i' direction='in'/><arg type='b' direction='out'/></method>
<method name='AboutToShowGroup'><arg type='ai' direction='in'/><arg type='ai' direction='out'/><arg type='ai' direction='out'/></method>
<property name='Version' type='u' access='read'/><property name='TextDirection' type='s' access='read'/>
<property name='Status' type='s' access='read'/><property name='IconThemePath' type='as' access='read'/>
</interface></node>"#;

pub fn tray(window: &gtk::ApplicationWindow, enabled: Rc<Cell<bool>>) -> Option<(gio::DBusConnection, Vec<gio::RegistrationId>)> {
    let bus = window.application()?.dbus_connection()?;
    let info = gio::DBusNodeInfo::for_xml(ITEM).ok()?.lookup_interface("org.kde.StatusNotifierItem")?;
    let menu_info = gio::DBusNodeInfo::for_xml(MENU).ok()?.lookup_interface("com.canonical.dbusmenu")?;
    let pixmap = tray_pixels();
    let item_window = window.downgrade();
    let registration = bus.register_object("/StatusNotifierItem", &info)
        .method_call(move |_, _, _, _, method, _, invocation| {
            if matches!(method, "Activate" | "SecondaryActivate") {
                if let Some(window) = item_window.upgrade() { window.present(); }
            }
            invocation.return_value(None);
        })
        .property(move |_, _, _, _, key| match key {
            "Category" => "Communications".to_variant(),
            "Id" => "aether-vpn".to_variant(),
            "Title" => "Aether VPN".to_variant(),
            "Status" => "Active".to_variant(),
            "IconName" => if pixmap.n_children() > 0 { "" } else { "aether-vpn" }.to_variant(),
            "IconPixmap" => pixmap.clone(),
            "Menu" => glib::variant::ObjectPath::try_from("/Menu").unwrap().to_variant(),
            "WindowId" => 0_u32.to_variant(),
            "ItemIsMenu" => false.to_variant(),
            _ => "".to_variant(),
        }).build().ok()?;
    let widget = window.downgrade();
    let menu_registration = bus.register_object("/Menu", &menu_info)
        .method_call({
            let enabled = enabled.clone();
            move |_, _, _, _, method, parameters, invocation| {
                match method {
                    "GetLayout" => {
                        let parent = parameters.get::<(i32, i32, Vec<String>)>().map(|v| v.0).unwrap_or(0);
                        let root = if parent == 0 {
                            layout_node_with_children(0, "", vec![
                                layout_node(1, "Открыть"),
                                layout_node(2, if enabled.get() { "Отключить" } else { "Включить" }),
                                layout_node(3, "Выход"),
                            ])
                        } else if (1..=3).contains(&parent) {
                            layout_node(parent, menu_label(parent, enabled.get()))
                        } else {
                            layout_node(parent, "")
                        };
                        invocation.return_value(Some(&glib::Variant::tuple_from_iter([1_u32.to_variant(), root])));
                    }
                    "GetGroupProperties" => {
                        let ids = parameters.get::<(Vec<i32>, Vec<String>)>().map(|v| v.0).unwrap_or_default();
                        let values: Vec<(i32, HashMap<&'static str, glib::Variant>)> = ids.into_iter().map(|id| {
                            let text = menu_label(id, enabled.get());
                            (id, menu_properties(id, text))
                        }).collect();
                        invocation.return_value(Some(&glib::Variant::tuple_from_iter([values.to_variant()])));
                    }
                    "GetProperty" => {
                        let (id, key) = parameters.get::<(i32, String)>().unwrap_or_default();
                        let text = menu_label(id, enabled.get());
                        let value = match key.as_str() {
                            "label" => text.to_variant(),
                            "enabled" | "visible" => true.to_variant(),
                            "children-display" if id == 0 => "submenu".to_variant(),
                            _ => "".to_variant(),
                        };
                        invocation.return_value(Some(&glib::Variant::tuple_from_iter([value.to_variant()])));
                    }
                    "Event" => {
                        let id = parameters.get::<(i32, String, glib::Variant, u32)>().map(|v| v.0).unwrap_or_default();
                        if let Some(window) = widget.upgrade() {
                            activate_menu_item(&window, id);
                        }
                        invocation.return_value(None);
                    }
                    "EventGroup" => {
                        if let Some(events) = parameters.get::<(Vec<(i32, String, glib::Variant, u32)>,)>() {
                            if let Some(window) = widget.upgrade() {
                                for (id, _, _, _) in events.0 {
                                    activate_menu_item(&window, id);
                                }
                            }
                        }
                        invocation.return_value(Some(&glib::Variant::tuple_from_iter([Vec::<(i32, String)>::new().to_variant()])));
                    }
                    // The menu label reflects live connection state. Ask hosts to
                    // fetch the current layout on each opening instead of reusing a cache.
                    "AboutToShow" => invocation.return_value(Some(&(true,).to_variant())),
                    "AboutToShowGroup" => {
                        let requested = parameters.get::<(Vec<i32>,)>().map(|v| v.0).unwrap_or_default();
                        let (updates, errors): (Vec<i32>, Vec<i32>) = requested.into_iter()
                            .partition(|id| (0..=3).contains(id));
                        invocation.return_value(Some(&(updates, errors).to_variant()));
                    }
                    _ => invocation.return_dbus_error("com.canonical.DBusMenu.Error", "Unknown method"),
                }
            }
        })
        .property(|_, _, _, _, key| match key {
            "Version" => 3_u32.to_variant(),
            "TextDirection" => "ltr".to_variant(),
            "Status" => "normal".to_variant(),
            "IconThemePath" => Vec::<String>::new().to_variant(),
            _ => "".to_variant(),
        }).build().ok()?;
    let answer = bus.call_sync(
        Some("org.kde.StatusNotifierWatcher"), "/StatusNotifierWatcher",
        "org.kde.StatusNotifierWatcher", "RegisterStatusNotifierItem",
        Some(&("/StatusNotifierItem",).to_variant()), None, gio::DBusCallFlags::NONE, 800,
        None::<&gio::Cancellable>,
    );
    if answer.is_err() {
        let _ = bus.unregister_object(registration);
        let _ = bus.unregister_object(menu_registration);
        return None;
    }
    Some((bus, vec![registration, menu_registration]))
}

fn menu_label(id: i32, enabled: bool) -> &'static str {
    match id {
        1 => "Открыть",
        2 if enabled => "Отключить",
        2 => "Включить",
        3 => "Выход",
        _ => "",
    }
}

fn activate_menu_item(window: &gtk::ApplicationWindow, id: i32) {
    match id {
        1 => window.present(),
        2 => { let _ = gtk::prelude::WidgetExt::activate_action(window, "win.toggle", None); }
        3 => { let _ = gtk::prelude::WidgetExt::activate_action(window, "win.quit", None); }
        _ => {}
    }
}

fn layout_node(id: i32, label: &str) -> glib::Variant {
    layout_node_with_children(id, label, Vec::new())
}

fn layout_node_with_children(id: i32, label: &str, children: Vec<glib::Variant>) -> glib::Variant {
    let props = menu_properties(id, label);
    glib::Variant::tuple_from_iter([id.to_variant(), props.to_variant(), children.to_variant()])
}

fn menu_properties(id: i32, label: &str) -> HashMap<&'static str, glib::Variant> {
    let mut props = HashMap::from([
        ("label", label.to_variant()),
        ("enabled", true.to_variant()),
        ("visible", true.to_variant()),
    ]);
    if id == 0 { props.insert("children-display", "submenu".to_variant()); }
    props
}

fn tray_pixels() -> glib::Variant {
    tray_icon_images().to_variant()
}

fn tray_icon_images() -> Vec<(i32, i32, Vec<u8>)> {
    let loader = gtk::gdk_pixbuf::PixbufLoader::new();
    let source = loader.write(include_bytes!("../../desktop/aether-shield.png"))
        .and_then(|_| loader.close()).ok().and_then(|_| loader.pixbuf());
    let Some(source) = source else { return Vec::new(); };

    [16, 22, 32].into_iter().filter_map(|side| {
        let height = side - 2;
        let width = (source.width() * height / source.height()).max(1);
        let image = source.scale_simple(width, height, gtk::gdk_pixbuf::InterpType::Bilinear)?;
        let bytes = image.read_pixel_bytes();
        let bytes = bytes.as_ref();
        let mut argb = vec![0; (side * side * 4) as usize];
        let left = (side - width) / 2;
        let top = (side - height) / 2;
        for y in 0..height as usize {
            for x in 0..width as usize {
                let from = y * image.rowstride() as usize + x * image.n_channels() as usize;
                let to = ((top as usize + y) * side as usize + left as usize + x) * 4;
                // StatusNotifierItem carries pixels as ARGB32 in network byte order.
                argb[to..to + 4].copy_from_slice(&[
                    if image.has_alpha() { bytes[from + 3] } else { 255 },
                    bytes[from], bytes[from + 1], bytes[from + 2],
                ]);
            }
        }
        Some((side, side, argb))
    }).collect()
}

pub fn theme(window: &gtk::ApplicationWindow, display: &gdk::Display) {
    let style = gtk::CssProvider::new();
    let mut current = accent();
    apply(&style, &current);
    gtk::style_context_add_provider_for_display(display, &style, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
    let window = window.downgrade();
    glib::timeout_add_local(Duration::from_secs(2), move || {
        if window.upgrade().is_none() { return glib::ControlFlow::Break; }
        let next = accent();
        if current != next { apply(&style, &next); current = next; }
        glib::ControlFlow::Continue
    });
}

fn accent() -> String {
    if std::env::var("AETHER_DESKTOP_ACCENT").as_deref() != Ok("1") {
        return "#d1b5ff".into();
    }
    let directory = std::env::var_os("XDG_STATE_HOME").map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/state")));
    directory.and_then(|path| fs::read_to_string(path.join("omarchy/current/theme/colors.toml")).ok())
        .and_then(|text| parse_accent(&text)).unwrap_or_else(|| "#d1b5ff".into())
}

fn parse_accent(text: &str) -> Option<String> {
    text.lines().find_map(|line| {
        let (key, value) = line.split_once('=')?;
        let value = value.trim().trim_matches(['"', '\'']);
        (key.trim() == "accent" && value.len() == 7 && value.starts_with('#')
            && value.as_bytes()[1..].iter().all(u8::is_ascii_hexdigit)).then(|| value.to_owned())
    })
}

fn apply(style: &gtk::CssProvider, accent: &str) {
    let rgb = u32::from_str_radix(&accent[1..], 16).unwrap_or(0xd1b5ff);
    let channel = |shift: u32| {
        let value = ((rgb >> shift) & 255) as f64 / 255.0;
        if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) }
    };
    let foreground = if 0.2126 * channel(16) + 0.7152 * channel(8) + 0.0722 * channel(0) > 0.179 {
        "#151019"
    } else { "#ffffff" };
    style.load_from_data(&format!(
        "{}\n.aether button.connect, .aether button.connect:hover {{ background: {accent}; color: {foreground}; }}",
        include_str!("style.css")
    ));
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn tray_exports_padded_shield_in_status_notifier_format() {
        let icon = tray_pixels();
        assert_eq!(icon.type_().as_str(), "a(iiay)");
        let sizes = icon.get::<Vec<(i32, i32, Vec<u8>)>>().unwrap();
        assert_eq!(sizes.len(), 3);
        for (width, height, pixels) in sizes {
            assert_eq!(width, height);
            assert_eq!(pixels.len(), (width * height * 4) as usize);
            assert_eq!(&pixels[..4], &[0, 0, 0, 0]);
            assert!(pixels.chunks_exact(4).any(|p| p[0] > 170 && p[2] > 130 && p[3] > 130));
        }
    }

    #[test]
    fn accepts_only_hex_theme_accents() {
        assert_eq!(parse_accent("accent = \"#abcdef\"\n"), Some("#abcdef".into()));
        assert_eq!(parse_accent("accent = '#123456; bad'"), None);
    }
}
