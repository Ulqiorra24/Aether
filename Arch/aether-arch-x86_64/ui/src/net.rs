use aether_core::http::Request;
use base64::{engine::general_purpose::STANDARD, Engine};
use gtk::{glib, prelude::*};
use serde_json::Value;
use std::time::Duration;

pub fn poll(
    owner: &impl IsA<gtk::Widget>,
    mut request: Request,
    mut progress: impl FnMut(&Value) + 'static,
    finished: impl FnOnce(Result<Value, String>) + 'static,
) -> glib::SourceId {
    let owner = owner.as_ref().downgrade();
    let mut finished = Some(finished);
    glib::timeout_add_local(Duration::from_millis(80), move || {
        if owner.upgrade().is_none() { return glib::ControlFlow::Break; }
        let result = match request.poll() {
            Ok(None) => {
                if let Some(value) = request.progress() { progress(&value); }
                return glib::ControlFlow::Continue;
            }
            Ok(Some(value)) => Ok(value),
            Err(error) => Err(error),
        };
        finished.take().unwrap()(result);
        glib::ControlFlow::Break
    })
}

pub fn json(response: Value) -> Result<Value, String> {
    let status = response["status"].as_u64().unwrap_or(0);
    if !(200..300).contains(&status) {
        return Err(match status {
            0 if response["timeout"] == true => "Сервер не ответил вовремя".into(),
            0 => "Сетевой запрос завершился с ошибкой".into(),
            _ => format!("Ошибка сервера (HTTP {status})"),
        });
    }
    let bytes = STANDARD.decode(response["bodyBase64"].as_str().unwrap_or_default())
        .map_err(|_| "Не удалось прочитать ответ сервера")?;
    serde_json::from_slice(&bytes).map_err(|_| "Сервер вернул некорректные данные".into())
}

fn first_responding_profile(
    profiles: &[String], mut measure: impl FnMut(&str) -> Option<u128>,
) -> Option<(String, u128)> {
    profiles.iter().find_map(|uri| measure(uri).map(|latency| (uri.clone(), latency)))
}

pub fn measure_latency(
    button: &gtk::Button, targets: Vec<(Vec<String>, bool, gtk::Label)>,
    on_profile: impl Fn(usize, &str) + 'static,
    finished: impl Fn() + 'static,
) {
    use std::collections::{HashMap, HashSet};
    use std::sync::{atomic::{AtomicUsize, Ordering}, mpsc, Arc, OnceLock};

    if targets.is_empty() { return; }
    let mut seen = HashSet::new();
    let mut profiles = Vec::new();
    let targets: Vec<_> = targets.into_iter().map(|(uris, automatic, label)| {
        label.set_text("…");
        label.set_tooltip_text(Some(crate::locale::tr("Задержка HTTPS через сервер")));
        for uri in &uris {
            if seen.insert(uri.clone()) { profiles.push(uri.clone()); }
        }
        (uris, automatic, label.downgrade())
    }).collect();
    let profiles = Arc::new(profiles);
    let next = Arc::new(AtomicUsize::new(0));
    let interface = Arc::new(OnceLock::new());
    let (sender, receiver) = mpsc::channel();

    for _ in 0..profiles.len().min(4) {
        let (profiles, next, sender, interface) =
            (profiles.clone(), next.clone(), sender.clone(), interface.clone());
        std::thread::spawn(move || {
            let interface = interface.get_or_init(crate::connection::probe_interface);
            loop {
                let index = next.fetch_add(1, Ordering::Relaxed);
                let Some(uri) = profiles.get(index) else { break; };
                let result = crate::connection::https_latency(uri, interface.as_deref());
                if sender.send((uri.clone(), result)).is_err() { break; }
            }
        });
    }
    drop(sender);
    button.set_sensitive(false);
    let button = button.downgrade();
    let mut results = HashMap::new();
    let mut updated = HashSet::new();
    glib::timeout_add_local(Duration::from_millis(80), move || {
        let Some(button) = button.upgrade() else { return glib::ControlFlow::Break; };
        if targets.iter().all(|(_, _, label)| label.upgrade().is_none()) { return glib::ControlFlow::Break; }
        while let Ok((uri, result)) = receiver.try_recv() {
            results.insert(uri, result);
        }
        for (index, (uris, automatic, label)) in targets.iter().enumerate() {
            if updated.contains(&index) { continue; }
            let Some(label) = label.upgrade() else { continue; };
            let measure = |uri: &str| results.get(uri).copied().flatten();
            let result = if *automatic {
                if uris.iter().any(|uri| !results.contains_key(uri)) { continue; }
                uris.iter().filter_map(|uri| measure(uri).map(|ms| (uri.clone(), ms)))
                    .min_by_key(|(_, ms)| *ms)
            } else {
                let ready = uris.iter().take_while(|uri| results.contains_key(*uri));
                let count = ready.count();
                let result = first_responding_profile(&uris[..count], measure);
                if result.is_none() && count != uris.len() { continue; }
                result
            };
            updated.insert(index);
            if let Some((uri, ms)) = result {
                on_profile(index, &uri);
                label.set_text(&format!("{ms} {}", crate::locale::tr("мс")));
            } else {
                label.set_text("—");
                label.set_tooltip_text(Some(crate::locale::tr("Нет ответа через сервер")));
            }
        }
        if updated.len() == targets.len() {
            button.set_sensitive(true);
            finished();
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn uses_next_transport_when_the_first_does_not_respond() {
        let profiles = ["tcp".into(), "xhttp".into(), "grpc".into()];
        let result = first_responding_profile(&profiles, |uri| match uri {
            "tcp" => None,
            "xhttp" => Some(330),
            _ => panic!("a working profile was already found"),
        });
        assert_eq!(result, Some(("xhttp".into(), 330)));
        assert_eq!(first_responding_profile(&profiles, |_| None), None);
    }
}
