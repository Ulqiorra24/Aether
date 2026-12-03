use aether_core::{http::Request, settings, subscription, traffic, vpn};
use base64::{engine::general_purpose::STANDARD, Engine};
use gtk::{gio, prelude::*};
use serde_json::{json, Value};
use std::{env, path::PathBuf, time::Instant};
use url::Url;

const AUTO: &str = "Автовыбор (Быстрейший)";

/// Turn Unicode regional-indicator flag pairs into their ASCII country code.
/// This keeps subscription labels readable on Linux systems without an emoji font.
pub fn display_name(name: &str) -> String {
    let mut chars = name.chars().peekable();
    let mut display = String::with_capacity(name.len());
    while let Some(ch) = chars.next() {
        let first = ch as u32;
        if (0x1F1E6..=0x1F1FF).contains(&first) {
            if chars.peek().is_some_and(|next| (0x1F1E6..=0x1F1FF).contains(&(*next as u32))) {
                let second = chars.next().unwrap() as u32;
                display.push(char::from(b'A' + (first - 0x1F1E6) as u8));
                display.push(char::from(b'A' + (second - 0x1F1E6) as u8));
                continue;
            }
        }
        display.push(ch);
    }
    display
}

pub struct Session {
    pub account: Option<String>,
    pub days: Option<i64>,
    pub selected: String,
    pub subscription_url: Option<String>,
}

impl Session {
    pub fn load() -> Result<Self, String> {
        let data = load_settings()?;
        let account = data["userEmail"].as_str().filter(|account| !account.trim().is_empty());
        let logged_in = data["isLoggedIn"].as_bool() == Some(true)
            && data["userToken"].as_str().is_some_and(|token| !token.trim().is_empty());
        Ok(Self {
            account: account.filter(|_| logged_in).map(str::to_owned),
            days: data["subExpireDays"].as_i64(),
            selected: data["selectedServer"].as_str().unwrap_or(AUTO).to_owned(),
            subscription_url: data["subscriptionUrl"].as_str().map(str::to_owned),
        })
    }

    pub fn subscription(&self) -> Result<Request, String> {
        let account = self.account.as_deref().ok_or("Войди в аккаунт, чтобы загрузить серверы")?;
        let url = self.subscription_url.as_deref()
            .filter(|value| Url::parse(value).is_ok_and(|url| {
                url.scheme() == "https" && url.host_str() == Some("mikaela-go.ru")
                    && url.path().starts_with("/sub/") && url.username().is_empty() && url.password().is_none()
            }))
            .map(str::to_owned)
            .unwrap_or_else(|| {
                let mut url = Url::parse("https://mikaela-go.ru/sub/").unwrap();
                url.path_segments_mut().unwrap().pop_if_empty().push(account);
                url.to_string()
            });
        Request::start(&json!({
            "url": url, "headers": {"User-Agent": "Aether-Linux"},
            "followRedirects": true,
        }))
    }
}

pub fn watch_subscription_days(
    label: &gtk::Label,
    render: impl Fn(&gtk::Label, Option<i64>) + 'static,
) {
    let update = move |label: &gtk::Label| {
        let days = Session::load().ok()
            .filter(|session| session.account.is_some()).and_then(|session| session.days);
        render(label, days);
    };
    let monitor = settings_path().ok().and_then(|path| {
        gio::File::for_path(path)
            .monitor_file(gio::FileMonitorFlags::WATCH_MOVES, gio::Cancellable::NONE).ok()
    });
    update(label);
    if let Some(monitor) = monitor {
        let label_ref = label.downgrade();
        let update = std::rc::Rc::new(update);
        let on_change = update.clone();
        monitor.connect_changed(move |_, _, _, _| {
            if let Some(label) = label_ref.upgrade() { on_change(&label); }
        });
        label.connect_map(move |label| update(label));
        label.connect_destroy(move |_| { monitor.cancel(); });
    } else {
        label.connect_map(update);
    }
}

pub fn settings_path() -> Result<PathBuf, String> {
    let directory = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|path| path.is_absolute())
        .or_else(|| env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")))
        .ok_or("Каталог настроек недоступен")?;
    Ok(directory.join("AetherVPN/LinuxApp.json"))
}

pub fn load_settings() -> Result<Value, String> {
    settings::apply("load", &json!({"path": settings_path()?}))
}

pub fn save_settings(changes: Value) -> Result<(), String> {
    settings::apply("save", &json!({"path": settings_path()?, "changes": changes})).map(|_| ())
}

pub struct NodeDetails {
    pub name: String,
    pub endpoint: String,
    pub uri: String,
    pub protocol: String,
    pub host: Option<String>,
    pub candidates: Vec<String>,
    pub automatic: bool,
    pub location: Option<String>,
}

impl NodeDetails {
    pub fn connection_uri(&self) -> &str {
        // Subscription labels can change without changing the proxy configuration.
        profile_identity(&self.uri)
    }

    pub fn contains_profile(&self, uri: &str) -> bool {
        self.candidates.iter().any(|candidate| profile_identity(candidate) == uri)
    }

    pub fn set_profile(&mut self, uri: &str) -> Option<()> {
        let outbound = vpn::node_outbound(uri).ok()?;
        let (address, port, protocol, host) = vpn::node_endpoint(&outbound)?;
        self.uri = uri.to_owned();
        self.endpoint = if address.contains(':') && !address.starts_with('[') {
            format!("[{address}]:{port}")
        } else {
            format!("{address}:{port}")
        };
        self.protocol = protocol;
        self.host = host;
        self.location = subscription::profile_label(uri)
            .filter(|label| !label.contains("Автовыбор"))
            .map(|label| subscription::country_group(&label));
        Some(())
    }
}

pub fn active_index(items: &[NodeDetails], name: &str, uri: &str, grouped: bool) -> Option<usize> {
    let by_name = || items.iter().position(|node| node.name == name);
    let concrete = || items.iter().position(|node| !node.automatic && node.contains_profile(uri));
    if grouped { by_name().or_else(concrete) }
    else { concrete().or_else(by_name) }
}

pub fn profile_identity(uri: &str) -> &str {
    uri.split_once('#').map_or(uri, |(profile, _)| profile)
}

pub fn subscription_days(response: &Value) -> Option<i64> {
    let header = response["headers"]["subscription-userinfo"].as_str()?;
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).ok()?.as_secs() as i64;
    let days = subscription::expiry_days(header, now);
    days["days"].as_i64().or_else(|| {
        let expiry: i64 = header.split(';').find_map(|field| field.trim().strip_prefix("expire="))?.parse().ok()?;
        (expiry > 0 && expiry <= now).then_some(0)
    })
}

pub fn nodes(response: &Value, grouped: bool) -> Result<Vec<NodeDetails>, String> {
    let status = response["status"].as_u64().unwrap_or(0);
    if status != 200 {
        return Err(if status > 0 { format!("Подписка недоступна (HTTP {status})") }
                   else { "Не удалось загрузить подписку".to_owned() });
    }
    let bytes = STANDARD.decode(response["bodyBase64"].as_str().unwrap_or_default())
        .map_err(|_| "Не удалось прочитать подписку")?;
    let text = vpn::decode_subscription(&String::from_utf8_lossy(&bytes));
    let data = subscription::parse(&text, 0);
    let smart = data["smart"].as_array().map(Vec::as_slice).unwrap_or_default();
    let raw = data["raw"].as_array().map(Vec::as_slice).unwrap_or_default();
    let automatic_candidates: Vec<_> = raw.iter()
        .filter(|row| row["flagIcon"] != "⚡")
        .filter_map(|row| row["uri"].as_str().map(str::to_owned))
        .collect();
    let rows = if grouped { smart } else { raw };
    let nodes: Vec<_> = rows.iter().filter_map(|row| {
        let name = row["name"].as_str()?;
        let selected = subscription::select(name, smart, raw);
        let uri = if grouped { selected["uri"].as_str()? } else { row["uri"].as_str()? };
        let automatic = row["flagIcon"] == "⚡" && !automatic_candidates.is_empty();
        let candidates = if automatic {
            automatic_candidates.clone()
        } else {
            row["uris"].as_array().map(|uris| {
                uris.iter().filter_map(Value::as_str).map(str::to_owned).collect()
            }).unwrap_or_else(|| vec![uri.to_owned()])
        };
        let uri = if grouped {
            candidates.iter().find(|profile| {
                vpn::node_outbound(profile).ok()
                    .and_then(|outbound| vpn::node_endpoint(&outbound))
                    .is_some()
            }).cloned().unwrap_or_else(|| uri.to_owned())
        } else {
            uri.to_owned()
        };
        let mut node = NodeDetails {
            name: name.to_owned(),
            uri: String::new(),
            endpoint: String::new(),
            protocol: String::new(),
            host: None,
            candidates,
            automatic,
            location: None,
        };
        node.set_profile(&uri)?;
        Some(node)
    }).collect();
    if nodes.is_empty() {
        return Err("В подписке нет поддерживаемых узлов VLESS / VMess / Trojan / Shadowsocks".into());
    }
    Ok(nodes)
}

#[derive(Default)]
pub struct Traffic {
    previous: Option<(u64, u64, Instant)>,
}

impl Traffic {
    pub fn sample(&mut self) -> (bool, String, String) {
        let (rx, tx, elapsed) = self.previous.map_or((0, 0, 0), |(rx, tx, time)| {
            (rx, tx, time.elapsed().as_millis() as i64)
        });
        let sample = traffic::read(rx, tx, elapsed);
        let counter = |name| sample[name].as_str()?.parse::<u64>().ok();
        self.previous = counter("rx").zip(counter("tx")).map(|(rx, tx)| (rx, tx, Instant::now()));
        let rate = |name| sample[name].as_str().unwrap_or("0 Б/с").to_owned();
        (vpn::active_tunnel().as_deref() == Some("aether-xray"),
         rate("down"), rate("up"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn extracts_public_details_without_exposing_profile_credentials() {
        let profile = "vless://11111111-2222-4333-8444-555555555555@example.org:443?type=xhttp&security=reality&pbk=secret&sni=front.example&host=transport.example#%F0%9F%87%B5%F0%9F%87%B1";
        let response = json!({"status": 200, "bodyBase64": STANDARD.encode(profile)});
        let rows = nodes(&response, true).unwrap();
        assert_eq!(nodes(&response, false).unwrap().len(), 1);
        assert!(!rows.is_empty());
        assert_eq!(rows[0].endpoint, "example.org:443");
        assert_eq!(rows[0].protocol, "VLESS / XHTTP");
        assert_eq!(rows[0].host.as_deref(), Some("transport.example"));
    }

    #[test]
    fn grouped_country_uses_a_valid_profile_when_first_candidate_is_invalid() {
        let invalid = "vless://11111111-2222-4333-8444-555555555555@bad.example:443?type=tcp&security=reality#🇫🇮 broken";
        let valid = "vless://11111111-2222-4333-8444-555555555555@helsinki.example:443?type=tcp&security=tls&sni=front.example#🇫🇮 tcp";
        let response = json!({"status": 200, "bodyBase64": STANDARD.encode(format!("{invalid}\n{valid}"))});
        let rows = nodes(&response, true).unwrap();
        let finland = rows.iter().find(|row| row.name == "🇫🇮 Финляндия").unwrap();
        assert_eq!(finland.endpoint, "helsinki.example:443");
        assert_eq!(finland.candidates.len(), 2);
    }

    #[test]
    fn subscription_keeps_all_finland_reality_profiles_with_xray_parameter_names() {
        let id = "11111111-2222-4333-8444-555555555555";
        let profiles = [
            format!("vless://{id}@helsinki.example:443?type=tcp&security=reality&publicKey=key&serverName=front.example#🇫🇮 vless"),
            format!("vless://{id}@helsinki.example:443?type=xhttp&security=reality&publicKey=key&serverName=front.example#🇫🇮 xhttp"),
            format!("vless://{id}@helsinki.example:443?type=grpc&security=reality&publicKey=key&serverName=front.example#🇫🇮 gRPC"),
        ];
        let response = json!({"status": 200, "bodyBase64": STANDARD.encode(profiles.join("\n"))});
        let rows = nodes(&response, false).unwrap();
        assert_eq!(rows.len(), 3);
        assert_eq!(rows.iter().map(|row| row.protocol.as_str()).collect::<Vec<_>>(), [
            "VLESS / TCP", "VLESS / XHTTP", "VLESS / GRPC",
        ]);
    }
}


#[cfg(test)]
#[test]
fn active_automatic_profile_retains_smart_row_and_selects_raw_transport() {
    let source = "vless://11111111-2222-4333-8444-555555555555@example.org:443";
    let xhttp = format!("{source}?type=xhttp");
    let body = format!("{source}#Автовыбор-test2\n{source}#🇫🇮 vless\n{xhttp}#🇫🇮 xhttp");
    let response = json!({"status":200,"bodyBase64":STANDARD.encode(body)});
    let mut smart = nodes(&response, true).unwrap();
    let raw = nodes(&response, false).unwrap();
    let name = "Автовыбор-test2";
    let index = active_index(&smart, name, &xhttp, true).unwrap();
    assert_eq!(smart[index].name, name);
    let candidate = smart[index].candidates.iter().find(|uri| profile_identity(uri) == xhttp).unwrap().clone();
    smart[index].set_profile(&candidate).unwrap();
    assert_eq!(smart[index].location.as_deref(), Some("🇫🇮 Финляндия"));
    assert_eq!(smart[index].protocol, "VLESS / XHTTP");
    let concrete = active_index(&raw, name, &xhttp, false).unwrap();
    assert_eq!(raw[concrete].name, "🇫🇮 xhttp");
}
