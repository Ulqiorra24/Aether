use base64::engine::{GeneralPurpose, GeneralPurposeConfig};
use base64::{alphabet, engine::DecodePaddingMode, Engine};
use percent_encoding::percent_decode_str;
use serde_json::{json, Value};
use url::{Host, Url};
use uuid::Uuid;

pub fn decode_subscription(data: &str) -> String {
    let metadata_free = data.replace('\u{feff}', "");
    let payload = metadata_free
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty() && !line.starts_with('#'))
        .collect::<Vec<_>>()
        .join("\n");
    if payload.lines().all(|line| valid_node(line)) {
        return payload;
    }
    let decoder = GeneralPurpose::new(
        &alphabet::STANDARD,
        GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent),
    );
    decoder
        .decode(payload.bytes().filter(|byte| !byte.is_ascii_whitespace()).collect::<Vec<_>>())
        .map(|bytes| String::from_utf8_lossy(&bytes).replace('\u{feff}', ""))
        .unwrap_or_default()
}

fn parse_vless(uri: &str) -> Option<Url> {
    let url = Url::parse(uri.trim()).ok()?;
    let uuid = Uuid::parse_str(&decode(url.username())).ok()?;
    (url.scheme() == "vless"
        && url.host().is_some()
        && url.port().is_some_and(|port| port > 0)
        && !uuid.is_nil())
        .then_some(url)
}

fn decode(value: &str) -> String {
    percent_decode_str(value).decode_utf8_lossy().into_owned()
}

pub fn valid_vless(uri: &str) -> bool {
    parse_vless(uri).is_some()
}

pub fn valid_node(uri: &str) -> bool {
    let value = uri.trim();
    value.starts_with("vless://") || value.starts_with("vmess://")
        || value.starts_with("trojan://") || value.starts_with("ss://")
}

pub fn node_outbound(uri: &str) -> Result<Value, String> {
    let value = uri.trim();
    if value.starts_with("vless://") { return vless_outbound(value); }
    if value.starts_with("vmess://") { return vmess_outbound(value); }
    if value.starts_with("trojan://") { return trojan_outbound(value); }
    if value.starts_with("ss://") { return shadowsocks_outbound(value); }
    Err("Неподдерживаемый формат сервера подписки".to_owned())
}

fn vmess_outbound(uri: &str) -> Result<Value, String> {
    let encoded = uri.strip_prefix("vmess://").ok_or("Некорректный VMess URI")?;
    let bytes = GeneralPurpose::new(&alphabet::STANDARD, GeneralPurposeConfig::new()
        .with_decode_padding_mode(DecodePaddingMode::Indifferent))
        .decode(encoded).map_err(|_| "Некорректный VMess URI")?;
    let data: Value = serde_json::from_slice(&bytes).map_err(|_| "Некорректный VMess URI")?;
    let string = |key: &str, fallback: &str| data[key].as_str().unwrap_or(fallback).to_owned();
    let address = string("add", "");
    let port = data["port"].as_u64().or_else(|| data["port"].as_str()?.parse().ok()).unwrap_or(0);
    let id = string("id", "");
    if address.is_empty() || port == 0 || Uuid::parse_str(&id).is_err() {
        return Err("Некорректные параметры VMess".to_owned());
    }
    let net = string("net", "tcp").to_lowercase();
    let tls = string("tls", "");
    let security = if tls == "reality" { "reality" } else if !tls.is_empty() { "tls" } else { "none" };
    let mut stream = json!({"network":if net == "splithttp" {"xhttp"} else {&net},"security":security});
    let sni = string("sni", &string("host", &address));
    if security == "tls" { stream["tlsSettings"] = json!({"serverName":sni,"fingerprint":string("fp","chrome")}); }
    if security == "reality" { stream["realitySettings"] = json!({"serverName":sni,"publicKey":string("pbk",""),"shortId":string("sid",""),"fingerprint":string("fp","chrome")}); }
    match net.as_str() {
        "ws" => stream["wsSettings"] = json!({"path":string("path","/"),"headers":{"Host":string("host",&address)}}),
        "grpc" => stream["grpcSettings"] = json!({"serviceName":string("path",""),"multiMode":false}),
        "http" | "h2" => stream["httpSettings"] = json!({"path":string("path","/"),"host":[string("host",&address)]}),
        "splithttp" | "xhttp" => stream["xhttpSettings"] = json!({"path":string("path","/"),"host":string("host",""),"mode":string("mode","auto")}),
        _ => {}
    }
    Ok(json!({"tag":"proxy","protocol":"vmess","settings":{"vnext":[{"address":address,"port":port,"users":[{"id":id,"alterId":data["aid"].as_str().and_then(|v|v.parse::<u64>().ok()).or(data["aid"].as_u64()).unwrap_or(0),"security":string("scy","auto")}]}]},"streamSettings":stream}))
}

fn uri_query(url: &Url, key: &str, fallback: &str) -> String {
    url.query_pairs().find(|(k,_)| k == key).map(|(_,v)|v.into_owned()).unwrap_or_else(||fallback.to_owned())
}

fn trojan_outbound(uri: &str) -> Result<Value, String> {
    let url = Url::parse(uri).map_err(|_| "Некорректный Trojan URI")?;
    let address = url.host_str().unwrap_or_default();
    let port = url.port().unwrap_or(0);
    let password = percent_decode_str(url.username()).decode_utf8_lossy().to_string();
    if address.is_empty() || port == 0 || password.is_empty() { return Err("Некорректные параметры Trojan".to_owned()); }
    let sni = uri_query(&url,"sni",address);
    let net = uri_query(&url,"type","tcp");
    let mut stream = json!({"network":net,"security":"tls","tlsSettings":{"serverName":sni,"fingerprint":uri_query(&url,"fp","chrome")}});
    match net.as_str() {
        "ws" => stream["wsSettings"] = json!({"path":uri_query(&url,"path","/"),"headers":{"Host":uri_query(&url,"host",address)}}),
        "grpc" => stream["grpcSettings"] = json!({"serviceName":uri_query(&url,"serviceName",""),"multiMode":false}),
        "xhttp" | "splithttp" => { stream["network"] = json!("xhttp"); stream["xhttpSettings"] = json!({"path":uri_query(&url,"path","/"),"host":uri_query(&url,"host",""),"mode":uri_query(&url,"mode","auto")}); },
        _ => {}
    }
    Ok(json!({"tag":"proxy","protocol":"trojan","settings":{"servers":[{"address":address,"port":port,"password":password}]},"streamSettings":stream}))
}

fn shadowsocks_outbound(uri: &str) -> Result<Value, String> {
    let raw = uri.strip_prefix("ss://").ok_or("Некорректный Shadowsocks URI")?.split('#').next().unwrap_or_default();
    let (auth, server) = raw.rsplit_once('@').ok_or("Некорректный Shadowsocks URI")?;
    let decoded_auth = if auth.contains(':') { None } else {
        GeneralPurpose::new(&alphabet::URL_SAFE, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent)).decode(auth).ok()
            .or_else(|| GeneralPurpose::new(&alphabet::STANDARD, GeneralPurposeConfig::new().with_decode_padding_mode(DecodePaddingMode::Indifferent)).decode(auth).ok())
            .and_then(|b|String::from_utf8(b).ok())
    };
    let auth = decoded_auth.as_deref().unwrap_or(auth);
    let (method,password) = auth.split_once(':').ok_or("Некорректный Shadowsocks URI")?;
    let url = Url::parse(&format!("ss://{}",server)).map_err(|_| "Некорректный Shadowsocks URI")?;
    let address = url.host_str().unwrap_or_default(); let port = url.port().unwrap_or(0);
    if method.is_empty() || password.is_empty() || address.is_empty() || port == 0 { return Err("Некорректные параметры Shadowsocks".to_owned()); }
    Ok(json!({"tag":"proxy","protocol":"shadowsocks","settings":{"servers":[{"address":address,"port":port,"method":method,"password":password}]}}))
}

pub fn node_endpoint(outbound: &Value) -> Option<(String, u64, String, Option<String>)> {
    let protocol = outbound["protocol"].as_str()?;
    let server = if protocol == "vless" || protocol == "vmess" { &outbound["settings"]["vnext"][0] } else { &outbound["settings"]["servers"][0] };
    let address = server["address"].as_str()?.to_owned(); let port=server["port"].as_u64()?;
    let stream=&outbound["streamSettings"];
    let network=stream["network"].as_str().unwrap_or("tcp").to_uppercase();
    let host=stream["xhttpSettings"]["host"].as_str().filter(|s|!s.is_empty()).or_else(||stream["realitySettings"]["serverName"].as_str()).or_else(||stream["tlsSettings"]["serverName"].as_str()).map(str::to_owned);
    Some((address,port,format!("{} / {}",protocol.to_uppercase(),network),host))
}

pub fn vless_outbound(uri: &str) -> Result<Value, String> {
    let url = parse_vless(uri)
        .ok_or_else(|| "Выберите действующий сервер VLESS из подписки.".to_owned())?;
    let query: Vec<_> = url
        .query()
        .unwrap_or_default()
        .split('&')
        .map(|item| item.split_once('=').unwrap_or((item, "")))
        .collect();
    let get = |name: &str, fallback: &str| {
        query
            .iter()
            .find(|(key, _)| decode(key) == name)
            .map(|(_, value)| decode(value))
            .unwrap_or_else(|| fallback.to_owned())
    };
    let get_any = |names: &[&str], fallback: &str| {
        names.iter().find_map(|name| {
            query.iter().find(|(key, _)| decode(key) == *name)
                .map(|(_, value)| decode(value))
        }).unwrap_or_else(|| fallback.to_owned())
    };
    let host = match url.host() {
        Some(Host::Ipv6(address)) => address.to_string(),
        _ => decode(url.host_str().unwrap_or_default()).to_lowercase(),
    };
    let mut transport = get_any(&["type", "network"], "tcp").to_lowercase();
    if transport == "splithttp" {
        transport = "xhttp".to_owned();
    }
    let security = get("security", "none").to_lowercase();
    let mut stream = json!({"network": transport, "security": security});
    match security.as_str() {
        "reality" => {
            let key = get_any(&["pbk", "publicKey"], "");
            let server = get_any(&["sni", "serverName"], "");
            if key.is_empty() || server.is_empty() {
                return Err("В подписке отсутствуют параметры REALITY.".to_owned());
            }
            stream["realitySettings"] = json!({
                "serverName": server, "fingerprint": get("fp", "chrome"),
                "publicKey": key, "shortId": get_any(&["sid", "shortId"], ""),
                "spiderX": get_any(&["spx", "spiderX"], "/"),
            });
        }
        "tls" => {
            stream["tlsSettings"] = json!({
                "serverName": get_any(&["sni", "serverName"], &host), "fingerprint": get("fp", "chrome"),
            });
        }
        "none" => {}
        _ => return Err(format!("Неподдерживаемая защита VLESS: {security}")),
    }
    match transport.as_str() {
        "xhttp" => {
            let mut settings = json!({"path":get("path","/"),"mode":get("mode","auto")});
            let header = get("host", "");
            if !header.is_empty() {
                settings["host"] = json!(header);
            }
            let extra = get("extra", "");
            if !extra.is_empty() {
                settings["extra"] = serde_json::from_str::<Value>(&extra)
                    .ok()
                    .filter(Value::is_object)
                    .ok_or_else(|| "Некорректные параметры XHTTP extra в подписке.".to_owned())?;
            }
            stream["xhttpSettings"] = settings;
        }
        "grpc" => {
            stream["grpcSettings"] = json!({
                "serviceName": get_any(&["serviceName", "service_name", "path"], ""),
                "authority": get("authority", ""),
                "multiMode": get("mode", "") == "multi",
            });
        }
        "ws" => {
            stream["wsSettings"] = json!({
                "path": get("path", "/"), "headers": {"Host":get("host",&host)},
            });
        }
        "tcp" | "raw" => {}
        _ => return Err(format!("Неподдерживаемый транспорт VLESS: {transport}")),
    }

    let mut user = json!({"id":decode(url.username()),"encryption":get("encryption","none")});
    let flow = get("flow", "");
    if !flow.is_empty() {
        user["flow"] = json!(flow);
    }
    Ok(json!({
        "tag":"proxy","protocol":"vless",
        "settings":{"vnext":[{"address":host,"port":url.port(),"users":[user]}]},
        "streamSettings":stream,
    }))
}

pub fn active_tunnel() -> Option<String> {
    std::fs::read_dir("/sys/class/net").ok()?.flatten().find_map(|entry| {
        let path = entry.path();
        let name = entry.file_name().into_string().ok()?;
        if name != "aether-xray" && !path.join("tun_flags").exists() {
            return None;
        }
        let flags = std::fs::read_to_string(path.join("flags")).ok()?;
        let flags = u32::from_str_radix(flags.trim().strip_prefix("0x")?, 16).ok()?;
        (flags & 1 != 0).then_some(name) // Linux IFF_UP
    })
}

pub fn prepare_connection(
    uri: &str,
    bypass_lan: bool,
    bypass_ru: bool,
    public_ipv6: bool,
) -> Result<Value, String> {
    let mut config = xray_config(uri, bypass_lan, bypass_ru, public_ipv6)?;
    let proxy = &mut config["outbounds"][0];
    let transport = proxy["streamSettings"]["network"].clone();
    let security = proxy["streamSettings"]["security"].clone();
    let server = if matches!(proxy["protocol"].as_str(), Some("vless" | "vmess")) {
        &mut proxy["settings"]["vnext"][0]
    } else {
        &mut proxy["settings"]["servers"][0]
    };
    let host = server["address"].as_str().unwrap_or_default().to_owned();
    let port = server["port"].as_u64().unwrap_or_default();
    let mut resolved = None;
    if host.parse::<std::net::IpAddr>().is_err() {
        use std::net::ToSocketAddrs;

        // Resolve before TUN starts capturing DNS traffic; retry transient resolver failures.
        let mut addresses = Vec::new();
        let mut last_error = None;
        for attempt in 0..3 {
            match (host.as_str(), port as u16).to_socket_addrs() {
                Ok(results) => {
                    addresses = results.collect();
                    if !addresses.is_empty() { break; }
                }
                Err(error) => last_error = Some(error),
            }
            if attempt < 2 { std::thread::sleep(std::time::Duration::from_millis(250)); }
        }
        if addresses.is_empty() {
            let detail = last_error.map_or_else(|| "адреса не найдены".to_owned(), |error| error.to_string());
            return Err(format!("Не удалось получить IP VPN-узла {host}: {detail}"));
        }
        let address = addresses.iter().find(|address| address.is_ipv4())
            .or_else(|| addresses.first().filter(|_| public_ipv6))
            .ok_or_else(|| format!("У VPN-узла {host} нет доступного IP-адреса"))?;
        let address = address.ip().to_string();
        server["address"] = json!(address);
        resolved = Some(address);
    }
    config["log"] = json!({"loglevel": "info", "access": "none"});
    Ok(json!({
        "config": config, "host": host, "port": port,
        "transport": transport, "security": security, "resolved": resolved,
    }))
}

const LOCAL_IPV4: &[&str] = &[
    "0.0.0.0/8", "10.0.0.0/8", "100.64.0.0/10", "127.0.0.0/8",
    "169.254.0.0/16", "172.16.0.0/12", "192.168.0.0/16", "224.0.0.0/4",
    "255.255.255.255/32",
];
const LOCAL_IPV6: &[&str] = &["::/127", "fc00::/7", "fe80::/10", "ff00::/8"];

fn tun_routes(bypass_lan: bool) -> Vec<String> {
    use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

    if !bypass_lan {
        return vec!["0.0.0.0/0".into(), "::/0".into()];
    }

    fn prefix_mask(length: u32) -> u128 {
        u128::MAX.checked_shl(128 - length).unwrap_or(0)
    }

    // Xray accepts inclusion prefixes. Split only where a local range overlaps.
    fn append_routes(
        network: u128, length: u32, excluded: &[(u128, u32)], ipv4: bool,
        routes: &mut Vec<String>,
    ) {
        let mut overlaps = false;
        for &(local, local_length) in excluded {
            let mask = prefix_mask(length.min(local_length));
            if network & mask == local & mask {
                if local_length <= length { return; }
                overlaps = true;
            }
        }
        if overlaps {
            let next_bit = 1_u128 << (127 - length);
            append_routes(network, length + 1, excluded, ipv4, routes);
            append_routes(network | next_bit, length + 1, excluded, ipv4, routes);
        } else {
            let address = if ipv4 {
                IpAddr::V4(Ipv4Addr::from((network >> 96) as u32))
            } else {
                IpAddr::V6(Ipv6Addr::from(network))
            };
            routes.push(format!("{address}/{length}"));
        }
    }

    let mut routes = Vec::new();
    for (ipv4, ranges) in [(true, LOCAL_IPV4), (false, LOCAL_IPV6)] {
        let excluded: Vec<_> = ranges.iter().map(|range| {
            let (ip, length) = range.split_once('/').unwrap();
            let address = match ip.parse::<IpAddr>().unwrap() {
                IpAddr::V4(ip) => u128::from(u32::from(ip)) << 96,
                IpAddr::V6(ip) => u128::from(ip),
            };
            (address, length.parse().unwrap())
        }).collect();
        append_routes(0, 0, &excluded, ipv4, &mut routes);
    }
    routes
}

pub fn xray_config(
    uri: &str,
    bypass_lan: bool,
    bypass_ru: bool,
    public_ipv6: bool,
) -> Result<Value, String> {
    let proxy = node_outbound(uri)?;
    let direct_strategy = if public_ipv6 { "UseIP" } else { "ForceIPv4" };
    let mut dns = vec![json!("1.1.1.1"), json!("localhost")];
    if bypass_ru {
        dns.insert(0, json!({
            "address":"77.88.8.8",
            "domains":["domain:ru","domain:su","domain:by","domain:kz","domain:xn--p1ai",
                       "domain:yandex.ru","domain:vk.com","domain:gosuslugi.ru","domain:sberbank.ru",
                       "domain:tbank.ru","domain:ozon.ru","domain:wb.ru"],
        }));
    }

    let mut rules = vec![
        json!({"type":"field","protocol":["quic"],"outboundTag":"block"}),
        json!({"type":"field","network":"udp","port":"443","outboundTag":"block"}),
        json!({"type":"field","outboundTag":"proxy","domain":[
            "domain:2ip.io","domain:2ip.ru","domain:2ip.me","domain:2ipcdn.com",
            "domain:whoer.net","domain:ipinfo.io","domain:speedtest.net",
        ]}),
    ];
    if bypass_lan {
        let mut local = vec!["geoip:private"];
        local.extend_from_slice(LOCAL_IPV4);
        local.extend_from_slice(LOCAL_IPV6);
        rules.insert(0, json!({"type":"field","outboundTag":"direct","ip":local}));
    }
    rules.push(json!({"type":"field","outboundTag":"direct","domain":[
        "domain:mikaela-go.ru","domain:app.mikaela-go.ru","domain:github.com",
        "domain:githubusercontent.com","domain:objects.githubusercontent.com",
        "domain:release-assets.githubusercontent.com",
    ]}));
    if bypass_ru {
        rules.push(json!({"type":"field","outboundTag":"direct","domain":[
            "domain:ru","domain:su","domain:by","domain:kz","domain:xn--p1ai","domain:yandex.ru",
            "domain:ya.ru","domain:vk.com","domain:vk.ru","domain:mail.ru","domain:ok.ru",
            "domain:gosuslugi.ru","domain:sberbank.ru","domain:tbank.ru","domain:tinkoff.ru",
            "domain:vtb.ru","domain:alfabank.ru","domain:ozon.ru","domain:wb.ru",
            "domain:wildberries.ru","geosite:category-ru","geosite:category-gov-ru",
            "geosite:category-bank-ru",
        ]}));
        rules.push(json!({"type":"field","outboundTag":"direct","ip":["geoip:ru"]}));
    }

    Ok(json!({
        "log":{"loglevel":"warning"},
        "outbounds":[proxy,
            {"tag":"direct","protocol":"freedom","streamSettings":{"sockopt":{"domainStrategy":direct_strategy}}},
            {"tag":"block","protocol":"blackhole"}],
        "dns":{"servers":dns},
        "routing":{"domainStrategy":"IPIfNonMatch","rules":rules},
        "inbounds":[
            {"tag":"tun-in","protocol":"tun","settings":{
                "name":"aether-xray","mtu":1500,"gateway":["172.28.0.1/30","fdfe:dcba:9888::1/126"],
                "autoOutboundsInterface":"auto","autoSystemRoutingTable":tun_routes(bypass_lan),
            },"sniffing":{"enabled":true,"destOverride":["http","tls","quic"],"routeOnly":public_ipv6}},
            {"tag":"socks-in","protocol":"socks","listen":"127.0.0.1","port":20808,"settings":{"udp":true}},
            {"tag":"http-in","protocol":"http","listen":"127.0.0.1","port":20809},
        ],
    }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::engine::general_purpose::STANDARD;

    const NODE: &str = "vless://11111111-2222-4333-8444-555555555555@example.org:443";

    #[test]
    fn resolves_xhttp_endpoint_without_changing_transport_identity() {
        let uri = NODE.replace("example.org", "localhost")
            + "?type=xhttp&security=reality&sni=tls.example&pbk=test&host=http.example&mode=stream-one";
        let prepared = prepare_connection(&uri, true, true, false).unwrap();
        let proxy = &prepared["config"]["outbounds"][0];
        assert_eq!(prepared["host"], "localhost");
        assert_eq!(prepared["resolved"], "127.0.0.1");
        assert_eq!(proxy["settings"]["vnext"][0]["address"], "127.0.0.1");
        assert_eq!(proxy["streamSettings"]["realitySettings"]["serverName"], "tls.example");
        assert_eq!(proxy["streamSettings"]["xhttpSettings"]["host"], "http.example");
    }


    #[test]
    fn reads_plain_and_encoded_subscription_with_metadata() {
        assert_eq!(decode_subscription(&format!("\u{feff}#meta\r\n{NODE}\r\n")), NODE);
        let encoded = STANDARD.encode(NODE);
        assert_eq!(decode_subscription(&format!("#meta\n{}", encoded.trim_end_matches('='))), NODE);
        assert!(decode_subscription("<html>not a subscription</html>").is_empty());
    }

    #[test]
    fn keeps_reality_transport_options_and_literal_plus() {
        let uri = format!("{NODE}?security=reality&pbk=key&sni=example.org&type=splithttp&path=%2Fv+a&mode=stream-one&extra=%7B%22value%22%3A1%7D");
        let out = vless_outbound(&uri).unwrap();
        assert_eq!(out["streamSettings"]["network"], "xhttp");
        assert_eq!(out["streamSettings"]["xhttpSettings"]["path"], "/v+a");
        assert_eq!(out["streamSettings"]["xhttpSettings"]["mode"], "stream-one");
        assert_eq!(out["streamSettings"]["xhttpSettings"]["extra"]["value"], 1);
        assert_eq!(out["streamSettings"]["realitySettings"]["publicKey"], "key");
    }

    #[test]
    fn validates_credentials_ports_and_security() {
        assert!(!valid_vless("vless://00000000-0000-0000-0000-000000000000@example.org:443"));
        assert!(!valid_vless(&NODE.replace(":443", ":0")));
        assert!(vless_outbound(&format!("{NODE}?security=reality&pbk=key")).is_err());
        assert!(vless_outbound(&format!("{NODE}?type=xhttp&extra=%5B%5D")).is_err());
        assert!(vless_outbound(&format!("{NODE}?type=invalid")).is_err());
    }

    #[test]
    fn excludes_local_addresses_from_system_tun_routes() {
        use std::net::IpAddr;

        let routes = tun_routes(true);
        let covered = |address: &str| {
            let address: IpAddr = address.parse().unwrap();
            routes.iter().any(|route| {
                let (network, length) = route.split_once('/').unwrap();
                let length: u32 = length.parse().unwrap();
                match (address, network.parse::<IpAddr>().unwrap()) {
                    (IpAddr::V4(ip), IpAddr::V4(network)) =>
                        u32::from(ip) >> (32 - length) == u32::from(network) >> (32 - length),
                    (IpAddr::V6(ip), IpAddr::V6(network)) =>
                        u128::from(ip) >> (128 - length) == u128::from(network) >> (128 - length),
                    _ => false,
                }
            })
        };
        for local in ["10.0.0.1", "100.127.255.255", "127.0.0.1", "169.254.1.1",
                      "172.16.0.1", "192.168.0.1", "224.0.0.251", "255.255.255.255",
                      "::1", "fd00::1", "fe80::1", "ff02::fb"] {
            assert!(!covered(local), "{local} must stay outside the TUN");
        }
        for public in ["1.1.1.1", "100.128.0.0", "172.32.0.0", "8.8.8.8", "2606:4700::1111"] {
            assert!(covered(public), "{public} must still go through the TUN");
        }
        assert_eq!(tun_routes(false), ["0.0.0.0/0", "::/0"]);
    }

    #[test]
    fn builds_tun_with_conservative_ipv4_strategy_and_ordered_routes() {
        let config = xray_config(NODE, true, true, false).unwrap();
        assert_eq!(config["inbounds"][0]["settings"]["name"], "aether-xray");
        assert_eq!(config["inbounds"][0]["sniffing"]["routeOnly"], false);
        assert_eq!(config["outbounds"][1]["streamSettings"]["sockopt"]["domainStrategy"], "ForceIPv4");
        assert_eq!(config["routing"]["rules"][0]["ip"][0], "geoip:private");
        assert_eq!(config["routing"]["rules"][1]["outboundTag"], "block");
        assert_eq!(config["routing"]["rules"][6]["ip"][0], "geoip:ru");
        let config = xray_config(NODE, false, false, true).unwrap();
        assert_eq!(config["routing"]["rules"].as_array().unwrap().len(), 4);
        assert_eq!(config["inbounds"][0]["sniffing"]["routeOnly"], true);
        assert_eq!(config["outbounds"][1]["streamSettings"]["sockopt"]["domainStrategy"], "UseIP");
    }
}
