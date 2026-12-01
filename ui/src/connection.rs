use aether_core::{process::Process, traffic, vpn};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::{data::NodeDetails, locale::tr, preferences::Preferences};

const XRAY: &str = "/opt/aether/bin/xray";

pub fn core_version() -> Option<String> {
    let output = std::process::Command::new(XRAY).arg("version").output().ok()?;
    if !output.status.success() { return None; }
    let text = std::str::from_utf8(&output.stdout).ok()?;
    text.lines().next()?.strip_prefix("Xray ")?.split_whitespace().next().map(str::to_owned)
}

struct Config(PathBuf);

impl Config {
    fn write(config: &serde_json::Value) -> io::Result<Self> {
        let runtime = std::env::var_os("XDG_RUNTIME_DIR")
            .map(PathBuf::from)
            .filter(|path| path.is_absolute())
            .ok_or_else(|| io::Error::other("Не задан XDG_RUNTIME_DIR"))?;
        let stamp = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_nanos();
        let directory = runtime.join(format!("aether-gtk-{}-{stamp}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&directory)?;
        let config_dir = Self(directory);
        let file = OpenOptions::new().write(true).create_new(true).mode(0o600)
            .open(config_dir.path())?;
        serde_json::to_writer(file, config)?;
        Ok(config_dir)
    }

    fn path(&self) -> PathBuf { self.0.join("xray.json") }
}

impl Drop for Config {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

#[derive(Default)]
pub struct Connection {
    process: Process,
    config: Option<Config>,
    connected_at: Option<Instant>,
    error: Option<String>,
}

impl Connection {
    pub fn owns_tunnel(&self) -> bool { self.process.running() }

    pub fn start(&mut self, node: &NodeDetails) {
        self.error = None;
        crate::logs::write("TUN", "Начало подключения GTK");
        if let Err(error) = self.start_inner(node) {
            self.fail(error);
        }
    }

    fn start_inner(&mut self, node: &NodeDetails) -> Result<(), String> {
        if let Some(tunnel) = vpn::active_tunnel() {
            return Err(format!("Сначала отключи VPN с интерфейсом {tunnel}"));
        }
        if !std::path::Path::new(XRAY).is_file() {
            return Err("Ядро Xray не найдено в /opt/aether/bin".to_owned());
        }

        let preferences = Preferences::load()?;
        let public_ipv6 = fs::read_to_string("/proc/net/if_inet6").is_ok_and(|table| {
            table.lines().any(|line| {
                line.split_whitespace().next().is_some_and(|ip| ip.starts_with(['2', '3']))
            })
        });
        let prepared = vpn::prepare_connection(&node.uri, preferences.bypass_lan, preferences.bypass_ru, public_ipv6)?;
        let config = Config::write(&prepared["config"]).map_err(|error| error.to_string())?;
        if let Some(tunnel) = vpn::active_tunnel() {
            return Err(format!("Сначала отключи VPN с интерфейсом {tunnel}"));
        }
        let generation = self.process.connection("begin", 0)["generation"].as_u64()
            .ok_or("Не удалось начать подключение")?;
        let path = config.path();
        self.process.start_connection(generation, XRAY, path.to_str().ok_or("Некорректный путь конфигурации")?)?;
        self.config = Some(config);
        Ok(())
    }

    pub fn stop(&mut self) {
        let was_running = self.process.running();
        self.error = self.process.stop().err();
        if was_running { crate::logs::write("TUN", "Xray остановлен"); }
        self.config = None;
        self.connected_at = None;
    }

    fn fail(&mut self, error: String) {
        self.stop();
        self.process.connection("failed", 0);
        crate::logs::write("TUN", &error);
        self.error = Some(error);
    }

    pub fn poll(&mut self) {
        if !self.process.running() { return; }
        let event = match self.process.poll() {
            Ok(event) => event,
            Err(error) => { self.fail(error); return; }
        };
        for entry in event["events"].as_array().into_iter().flatten() {
            if let Some(line) = entry["text"].as_str() { crate::logs::write("XRAY", line.trim()); }
        }
        if let Some(code) = event["exited"].as_i64() {
            self.fail(format!("Ядро Xray завершило работу (код {code})"));
            return;
        }
        let probe = &event["probe"];
        let Some(generation) = probe["generation"].as_u64() else { return; };
        if probe["ok"].as_bool() != Some(true) {
            let details = probe["details"].as_str().filter(|text| !text.is_empty()).unwrap_or("нет ответа");
            self.fail(format!("HTTPS-проверка через SOCKS не прошла: {details}"));
        } else if self.process.connection("verified", generation)["accepted"] == true {
            self.connected_at = Some(Instant::now());
            crate::logs::write("TUN", "HTTPS probe: HTTP 200 через SOCKS");
        }
    }

    pub fn status(&self, active_tun: bool) -> (&'static str, String) {
        if let Some(connected) = self.connected_at {
            return ("Сетевая защита включена", format!("{} · {}", tr("Время подключения"), traffic::uptime(connected.elapsed().as_secs() as i64)));
        }
        if self.owns_tunnel() {
            return ("Подключение…", tr("Ожидание ответа от Сетевой защиты").into());
        }
        if let Some(error) = &self.error {
            return ("Ошибка подключения", error.clone());
        }
        if active_tun {
            return ("Туннель Aether активен", tr("Туннелем управляет другой экземпляр").into());
        }
        ("Готовы к подключению", tr("Сетевая защита отключена").into())
    }

    pub fn uptime(&self) -> Option<String> {
        self.connected_at.map(|time| traffic::uptime(time.elapsed().as_secs() as i64))
    }
}

impl Drop for Connection {
    fn drop(&mut self) { self.stop(); }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stopping_preview_does_not_claim_an_external_tunnel() {
        let mut connection = Connection::default();
        connection.stop();
        assert!(!connection.owns_tunnel());
        assert_eq!(connection.status(true).0, "Туннель Aether активен");
        assert_eq!(connection.status(false).0, "Готовы к подключению");
    }
}
