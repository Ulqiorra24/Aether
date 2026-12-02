use serde_json::{Map, Value};
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::{atomic::{AtomicU64, Ordering}, Mutex};

static LOCK: Mutex<()> = Mutex::new(());
static TEMP_ID: AtomicU64 = AtomicU64::new(0);

fn read(path: &Path) -> io::Result<Option<Map<String, Value>>> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(io::Error::other),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn write(path: &Path, settings: &Map<String, Value>) -> io::Result<()> {
    let directory = path.parent().ok_or_else(|| io::Error::other("missing settings directory"))?;
    fs::create_dir_all(directory)?;
    let (temporary, mut file) = loop {
        let id = TEMP_ID.fetch_add(1, Ordering::Relaxed);
        let temporary = directory.join(format!(".settings-{}-{id}.tmp", std::process::id()));
        match OpenOptions::new().write(true).create_new(true).mode(0o600).open(&temporary) {
            Ok(file) => break (temporary, file),
            Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(error),
        }
    };
    let result = (|| {
        file.set_permissions(fs::Permissions::from_mode(0o600))?;
        serde_json::to_writer(&mut file, settings)?;
        file.write_all(b"\n")?;
        file.sync_all()?;
        fs::rename(&temporary, path)
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn legacy_settings(path: &Path) -> io::Result<Option<Map<String, Value>>> {
    let ini = match fs::read_to_string(path.with_extension("conf")) {
        Ok(ini) => ini,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let mut general = false;
    let mut settings = Map::new();
    for line in ini.lines() {
        let line = line.trim();
        if line.starts_with('[') {
            general = line == "[General]";
            continue;
        }
        if !general || line.starts_with([';', '#']) { continue; }
        let Some((key, value)) = line.split_once('=') else { continue; };
        let key = percent_encoding::percent_decode_str(key.trim()).decode_utf8_lossy();
        let value = decode_ini_value(value.trim());
        let parsed = match key.as_ref() {
            "isLoggedIn" | "bypassLan" | "bypassRu" | "killSwitch" | "autoConnect" => {
                Value::Bool(matches!(value.as_str(), "true" | "1"))
            }
            "subExpireDays" | "last_read_news_id" => match value.parse::<i64>() {
                Ok(value) => Value::from(value),
                Err(_) => continue,
            },
            key if key.starts_with("last_cleared_support_") => match value.parse::<i64>() {
                Ok(value) => Value::from(value),
                Err(_) => continue,
            },
            "userEmail" | "userToken" | "dnsProvider" | "selectedServer" | "subscriptionUrl" => Value::String(value),
            _ => continue,
        };
        settings.insert(key.into_owned(), parsed);
    }
    Ok(Some(settings))
}

fn decode_ini_value(raw: &str) -> String {
    let raw = raw.strip_prefix('"').and_then(|text| text.strip_suffix('"')).unwrap_or(raw);
    let raw = raw.strip_prefix("@@").map_or(std::borrow::Cow::Borrowed(raw), |tail| {
        std::borrow::Cow::Owned(format!("@{tail}"))
    });
    let mut chars = raw.chars().peekable();
    let mut units = Vec::new();
    while let Some(ch) = chars.next() {
        let ch = if ch != '\\' { ch } else {
            match chars.next() {
                Some('n') => '\n',
                Some('r') => '\r',
                Some('t') => '\t',
                Some('x') => {
                    let mut unit = 0_u16;
                    for _ in 0..4 {
                        let Some(hex) = chars.peek().and_then(|ch| ch.to_digit(16)) else { break; };
                        unit = unit * 16 + hex as u16;
                        chars.next();
                    }
                    units.push(unit);
                    continue;
                }
                Some(other) => other,
                None => '\\',
            }
        };
        units.extend_from_slice(ch.encode_utf16(&mut [0; 2]));
    }
    String::from_utf16_lossy(&units)
}

pub fn apply(action: &str, payload: &Value) -> Result<Value, String> {
    let path = Path::new(payload["path"].as_str().unwrap_or_default());
    if !path.is_absolute() {
        return Err("Не задан путь к настройкам".to_owned());
    }
    let _guard = LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let mut settings = read(path).map_err(|error| error.to_string())?;
    if action == "load" {
        if settings.is_none() {
            settings = match payload["legacy"].as_object() {
                Some(legacy) => Some(legacy.clone()),
                None => legacy_settings(path).map_err(|error| error.to_string())?,
            };
            if let Some(imported) = &settings {
                write(path, imported).map_err(|error| error.to_string())?;
            }
        }
        return Ok(Value::Object(settings.unwrap_or_default()));
    }

    let mut settings = settings.unwrap_or_default();
    match action {
        "save" => {
            let changes = payload["changes"].as_object().ok_or("Некорректные настройки")?;
            settings.extend(changes.clone());
        }
        "logout" => settings.retain(|key, _| {
            key == "last_read_news_id" || key.starts_with("last_cleared_support_")
        }),
        _ => return Err("Неизвестная команда настроек".to_owned()),
    }
    write(path, &settings).map_err(|error| error.to_string())?;
    Ok(Value::Object(settings))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn imports_qsettings_file_without_qt() {
        let directory = std::env::temp_dir().join(format!("aether-legacy-ini-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("LinuxApp.json");
        fs::write(path.with_extension("conf"), "[General]\nisLoggedIn=true\nuserEmail=test\nuserToken=fixture\nbypassLan=false\nsubExpireDays=14\n").unwrap();
        let imported = apply("load", &json!({"path":path})).unwrap();
        assert_eq!(imported["isLoggedIn"], true);
        assert_eq!(imported["userToken"], "fixture");
        assert_eq!(imported["bypassLan"], false);
        assert_eq!(imported["subExpireDays"], 14);
        assert!(path.is_file());
        assert_eq!(decode_ini_value(r#"\x41\xD83D\xDE00"#), "A😀");
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn migrates_once_preserves_markers_and_clears_session() {
        let directory = std::env::temp_dir().join(format!("aether-settings-test-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("LinuxApp.json");
        let migrated = apply("load", &json!({"path": path, "legacy": {
            "isLoggedIn": true, "userEmail": "test@example.org", "userToken": "test-token",
            "last_read_news_id": 17, "last_cleared_support_test": 19
        }})).unwrap();
        assert_eq!(migrated["userToken"], "test-token");
        apply("save", &json!({"path": path, "changes": {"selectedServer": "Test node"}})).unwrap();
        let saved = apply("load", &json!({"path": path, "legacy": {"userToken": "old"}})).unwrap();
        assert_eq!(saved["selectedServer"], "Test node");
        assert_eq!(saved["userToken"], "test-token");
        assert_eq!(fs::metadata(&path).unwrap().permissions().mode() & 0o777, 0o600);
        let cleared = apply("logout", &json!({"path": path})).unwrap();
        assert_eq!(cleared, json!({"last_read_news_id": 17, "last_cleared_support_test": 19}));
        fs::remove_dir_all(directory).unwrap();
    }
}
