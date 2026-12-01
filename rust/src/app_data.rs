use crate::{subscription, traffic};
use serde_json::{json, Value};
use std::cmp::Ordering;

fn text<'a>(item: &'a Value, key: &str, default: &'a str) -> &'a str {
    item[key].as_str().unwrap_or(default)
}

fn integer(value: &Value) -> i64 {
    value.as_i64()
        .or_else(|| value.as_str()?.trim().parse().ok())
        .or_else(|| value.as_bool().map(i64::from))
        .or_else(|| value.as_f64().map(|number| number.round() as i64))
        .unwrap_or_default()
}

fn list(value: &Value) -> &[Value] {
    value.as_array().map(Vec::as_slice).unwrap_or_default()
}

fn news(payload: &Value) -> Value {
    let last_read = integer(&payload["lastRead"]);
    let mut unread = 0;
    let items: Vec<_> = list(&payload["items"]).iter().map(|item| {
        let id = integer(&item["id"]);
        unread += usize::from(id > last_read);
        json!({
            "id":id,"text":text(item,"text",""),
            "timestamp":integer(&item["created_at"]),"date":text(item,"date","Сегодня"),
            "title":text(item,"title","Новость Aether"),
        })
    }).collect();
    json!({"items":items,"unread":unread})
}

fn support(payload: &Value) -> Value {
    let cleared_id = integer(&payload["clearedId"]);
    let cleared_time = integer(&payload["clearedTime"]);
    let items: Vec<_> = list(&payload["items"]).iter().filter_map(|item| {
        let id = integer(&item["id"]);
        let created = integer(&item["created_at"]);
        let was_cleared = if cleared_id > 0 && id > 0 {
            id <= cleared_id && (cleared_time <= 0 || created <= cleared_time)
        } else {
            cleared_time > 0 && created <= cleared_time
        };
        if was_cleared {
            return None;
        }
        let message = text(item, "message", "");
        let admin = item["is_admin"].as_bool().unwrap_or(false);
        Some(json!({
            "id":id,"text":message,"message":message,"isAdmin":admin,"is_admin":admin,
            "createdAt":created,"sender":if admin {"admin"} else {"user"},
        }))
    }).collect();
    json!({"items":items})
}

fn version_parts(value: &str) -> Vec<i32> {
    let value = value.trim();
    let value = value.strip_prefix(['v', 'V']).unwrap_or(value);
    value.split('-').next().unwrap_or_default().split('.')
        .filter(|part| !part.is_empty())
        .map(|part| part.trim().parse().unwrap_or_default())
        .collect()
}

fn newer(remote: &str, current: &str) -> bool {
    let remote = version_parts(remote);
    let current = version_parts(current);
    for index in 0..remote.len().max(current.len()) {
        let a = remote.get(index).copied().unwrap_or_default();
        let b = current.get(index).copied().unwrap_or_default();
        match a.cmp(&b) {
            Ordering::Greater => return true,
            Ordering::Less => return false,
            Ordering::Equal => {}
        }
    }
    false
}

pub fn transform(action: &str, payload: &Value) -> Result<Value, String> {
    match action {
        "settings" => crate::settings::apply(text(payload, "operation", ""), payload),
        "active_tunnel" => Ok(json!({"name": crate::vpn::active_tunnel()})),
        "prepare_connection" => crate::vpn::prepare_connection(
            text(payload, "uri", ""),
            payload["bypassLan"].as_bool().unwrap_or(false),
            payload["bypassRu"].as_bool().unwrap_or(false),
            payload["publicIpv6"].as_bool().unwrap_or(false),
        ),
        "diagnostics_append" => {
            let runtime = std::path::Path::new(text(payload, "runtime", ""));
            if !runtime.is_absolute() {
                return Err("Нет каталога диагностики".to_owned());
            }
            crate::diagnostics::append(runtime, text(payload, "timestamp", ""), text(payload, "message", ""))
                .map_err(|error| error.to_string())?;
            Ok(json!({}))
        }
        "subscription_preview" => Ok(subscription::preview(payload["smart"].as_bool().unwrap_or(false))),
        "subscription" => Ok(subscription::parse(text(payload,"content",""),integer(&payload["seed"]) as u32)),
        "node" => Ok(subscription::select(text(payload,"name",""),list(&payload["smart"]),list(&payload["raw"]))),
        "expiry" => Ok(subscription::expiry_days(text(payload,"header",""),integer(&payload["now"]))),
        "traffic" => {
            let parse = |key| text(payload,key,"").parse::<u64>().unwrap_or_default();
            Ok(traffic::read(parse("rx"), parse("tx"), integer(&payload["elapsed"])))
        }
        "uptime" => Ok(json!({"time":traffic::uptime(integer(&payload["seconds"]))})),
        "news" => Ok(news(payload)),
        "support" => Ok(support(payload)),
        "newer" => Ok(json!({"newer":newer(text(payload,"remote",""),text(payload,"current",""))})),
        "mirror" => {
            let github = integer(&payload["githubPing"]);
            let custom = integer(&payload["customPing"]);
            let url = if (custom >= 0 && (github < 0 || custom <= github)) || github < 0 {
                text(payload,"custom","")
            } else {
                text(payload,"github","")
            };
            Ok(json!({"url":url}))
        }
        "github_release" => {
            let tag = text(payload,"tag_name","").trim();
            let url = list(&payload["assets"]).iter()
                .find(|asset| text(asset,"name","").to_ascii_lowercase().ends_with(".tar.gz"))
                .map(|asset| text(asset,"browser_download_url","").trim())
                .unwrap_or_default();
            Ok(json!({"tag":tag,"url":url,"notes":text(payload,"body","").trim()}))
        }
        _ => Err("Неизвестная операция клиентских данных".to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_marker_preserves_new_message_in_same_second() {
        let items = json!({"clearedId":1,"clearedTime":20,"items":[
            {"id":"1","created_at":20,"message":"old"},
            {"id":2,"created_at":20,"message":"new","is_admin":true},
        ]});
        let result = support(&items);
        assert_eq!(result["items"].as_array().unwrap().len(), 1);
        assert_eq!(result["items"][0]["sender"], "admin");
    }

    #[test]
    fn compares_versions_and_counts_unread_items() {
        assert!(newer("v0.10-beta", "0.9"));
        assert!(!newer("0.4.0", "v0.4"));
        assert_eq!(news(&json!({"lastRead":1,"items":[{"id":"2"}]}))["unread"], 1);
    }
}
