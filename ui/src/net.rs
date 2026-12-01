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
