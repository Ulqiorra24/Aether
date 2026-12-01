use crate::vpn;
use percent_encoding::percent_decode_str;
use regex_lite::Regex;
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::LazyLock;

const COUNTRIES: [(&str, &str, &str); 6] = [
    ("🇳🇱", "NL", "Нидерланды"),
    ("🇵🇱", "PL", "Польша"),
    ("🇺🇸", "US", "США"),
    ("🇫🇮", "FI", "Финляндия"),
    ("🇹🇷", "TR", "Турция"),
    ("🇩🇪", "DE", "Германия"),
];
const AUTO: &str = "Автовыбор";

fn node(name: &str, details: &str, ping: u32) -> Value {
    let name_trimmed = name.trim();
    let (flag, clean) = if name_trimmed.contains('⚡') || name_trimmed.starts_with(AUTO) {
        ("⚡", name_trimmed.replace('⚡', ""))
    } else if let Some(&(flag, _, _)) = COUNTRIES.iter().find(|&(flag, _, _)| name_trimmed.contains(flag)) {
        (flag, name_trimmed.replace(flag, ""))
    } else {
        let flag = COUNTRIES.iter().find(|&(_, _, country)| name_trimmed.contains(country))
            .map(|x| x.0).unwrap_or("🌐");
        (flag, name_trimmed.to_owned())
    };
    let clean = clean.trim();
    json!({"name":name,"cleanTitle":if clean.is_empty() {name} else {clean},"flagIcon":flag,"subtext":details,"ping":ping})
}

fn label_with_uri(name: &str, details: &str, ping: u32, uri: &str) -> Value {
    let mut item = node(name, details, ping);
    item["uri"] = json!(uri);
    item
}

pub fn country_group(name: &str) -> String {
    static TRANSPORT: LazyLock<Regex> = LazyLock::new(|| Regex::new(
        r"(?i)\[(vless|vmess|trojan|ss|grpc|xhttp|reality|tcp|ws)\]|\((vless|vmess|trojan|ss|grpc|xhttp|reality|tcp|ws)\)|\b(vless|vmess|trojan|grpc|xhttp|reality)\b"
    ).unwrap());
    let clean = TRANSPORT.replace_all(name, "");
    let clean = clean.trim();
    country_groups(clean).unwrap_or_else(|| if clean.is_empty() {name.to_owned()} else {clean.to_owned()})
}

fn country_groups(name: &str) -> Option<String> {
    COUNTRIES.iter().find(|&&(flag, code, country)| name.contains(flag) || name.contains(code) || name.contains(country))
        .map(|(flag, _, country)| format!("{flag} {country}"))
}

fn auto_node() -> Value {
    node("⚡ Автовыбор (Быстрейший)", "Лучшая задержка: 34 мс (🇳🇱 vless)", 34)
}

pub fn preview(smart: bool) -> Value {
    let rows = if smart {
        vec![
            auto_node(),
            node("🇳🇱 Нидерланды", "34 мс · 3 серв.", 34),
            node("🇵🇱 Польша", "39 мс · 3 серв.", 39),
            node("🇺🇸 США", "36 мс · 3 серв.", 36),
        ]
    } else {
        [
            ("🇳🇱 vless", 34), ("🇳🇱 xhttp", 39), ("🇳🇱 gRPC", 40),
            ("🇵🇱 vless", 39), ("🇵🇱 xhttp", 42), ("🇺🇸 vless", 36),
        ].into_iter().map(|(name, ping)| node(name, &format!("{ping} мс"), ping)).collect()
    };
    json!({"items":rows})
}

pub fn profile_label(uri: &str) -> Option<String> {
    uri.split_once('#').map(|(_, value)| percent_decode_str(value).decode_utf8_lossy().into_owned())
}

pub fn parse(content: &str, mut seed: u32) -> Value {
    static DAYS: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"⏳\s*(\d+)[dD]").unwrap());
    let mut raw = Vec::new();
    let mut smart = vec![auto_node()];
    let mut groups: BTreeMap<String, (Vec<&str>, u32)> = BTreeMap::new();
    let mut days = None;
    for uri in content.split(['\r', '\n']).filter(|line| vpn::valid_node(line)) {
        let name = profile_label(uri)
            .unwrap_or_else(|| "Узел VPN".to_owned());
        if let Some(value) = DAYS.captures(&name).and_then(|m| m.get(1)?.as_str().parse::<i32>().ok()) {
            if value > 0 {
                days = value.checked_add(1).or(days);
            }
        }
        // Preserve the existing display-range estimate. It is not a measured latency.
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let ping = 30 + (seed >> 16) % 15;
        raw.push(label_with_uri(&name, &format!("{ping} мс"), ping, uri));
        if name.contains(AUTO) {
            smart.push(label_with_uri(&name, &format!("{ping} мс · 1 серв."), ping, uri));
            continue;
        }
        let item = groups.entry(country_group(&name)).or_insert_with(|| (Vec::new(), ping));
        item.1 = item.1.min(ping);
        item.0.push(uri);
    }
    let mut groups: Vec<_> = groups.into_iter().collect();
    groups.sort_by(|(left, _), (right, _)| left.encode_utf16().cmp(right.encode_utf16()));
    for (name, (uris, ping)) in groups {
        let mut row = label_with_uri(&name, &format!("{ping} мс · {} серв.", uris.len()), ping, uris[0]);
        row["uris"] = json!(uris);
        smart.push(row);
    }
    json!({"raw":raw,"smart":smart,"days":days})
}

pub fn select(name: &str, smart: &[Value], raw: &[Value]) -> Value {
    let find = |nodes: &[Value]| {
        nodes.iter().find(|node| node["name"] == name || node["cleanTitle"] == name)
            .map(|node| node["uri"].as_str().unwrap_or_default().to_owned())
    };
    let mut uri = find(raw).or_else(|| find(smart)).unwrap_or_default();
    if uri.is_empty() && name.contains(AUTO) {
        uri = raw.first().and_then(|node| node["uri"].as_str()).unwrap_or_default().to_owned();
    }
    json!({"uri":uri})
}

pub fn expiry_days(header: &str, now: i64) -> Value {
    static EXPIRY: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"expire=(\d+)").unwrap());
    let days = EXPIRY.captures(header).and_then(|m| {
        let expiry: i64 = m.get(1)?.as_str().parse().ok()?;
        let remaining = expiry.checked_sub(now)?;
        (remaining > 0).then(|| (remaining - 1) / 86_400 + 1)
    });
    json!({"days":days})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_polish_nodes_and_never_selects_an_unrelated_country() {
        let url = "vless://11111111-2222-4333-8444-555555555555@example.org:443";
        let poland = format!("{url}#🇵🇱 XHTTP");
        let items = parse(&format!("{url}#🇳🇱 VLESS\n{poland}\n{url}#🇵🇱 gRPC"), 50);
        let smart = items["smart"].as_array().unwrap();
        let raw = items["raw"].as_array().unwrap();
        assert_eq!(raw.len(), 3);
        assert_eq!(select("Польша", smart, raw)["uri"], poland);
        let group = smart.iter().find(|row| row["cleanTitle"] == "Польша").unwrap();
        assert_eq!(group["uris"], json!([poland, format!("{url}#🇵🇱 gRPC")]));
        assert_eq!(select("Германия", smart, raw)["uri"], "");
    }

    #[test]
    fn expiry_uses_ceiling_and_preserves_metadata_fallback() {
        assert_eq!(expiry_days("upload=9; expire=86401", 0)["days"], 2);
        assert!(expiry_days("expire=1", 1)["days"].is_null());
    }
}
