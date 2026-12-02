use aether_core::{http::curl_command, process::Process, traffic, vpn};
use std::fs::{self, DirBuilder, OpenOptions};
use std::io::{self, Read};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::PathBuf;
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use crate::{data::NodeDetails, locale::tr, preferences::Preferences};

const XRAY: &str = "/opt/aether/bin/xray";

fn xray_path() -> PathBuf {
    std::env::var_os("AETHER_XRAY_PATH").map(PathBuf::from)
        .or_else(|| std::env::var_os("APPDIR").map(PathBuf::from).map(|appdir| appdir.join("usr/bin/xray")))
        .unwrap_or_else(|| PathBuf::from(XRAY))
}

fn find_program(names: &[&str]) -> Option<PathBuf> {
    for name in names {
        let path = PathBuf::from(name);
        if path.is_absolute() && path.is_file() { return Some(path); }
    }
    let path = std::env::var_os("PATH")?;
    for directory in std::env::split_paths(&path) {
        for name in names {
            let candidate = directory.join(name);
            if candidate.is_file() { return Some(candidate); }
        }
    }
    None
}

fn same_file_contents(left: &PathBuf, right: &PathBuf) -> io::Result<bool> {
    let mut left = fs::File::open(left)?;
    let mut right = fs::File::open(right)?;
    let mut a = [0u8; 65536];
    let mut b = [0u8; 65536];
    loop {
        let na = left.read(&mut a)?;
        let nb = right.read(&mut b)?;
        if na != nb || a[..na] != b[..nb] { return Ok(false); }
        if na == 0 { return Ok(true); }
    }
}

fn prepare_appimage_xray() -> Result<PathBuf, String> {
    let appdir = std::env::var_os("APPDIR").map(PathBuf::from).ok_or("AppImage не передал путь APPDIR")?;
    let source_dir = appdir.join("usr/bin");
    let cache_home = std::env::var_os("XDG_CACHE_HOME").map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".cache")))
        .ok_or("Не задан каталог пользовательского кэша")?;
    let cache_dir = cache_home.join("aether-appimage").join(include_str!("../../VERSION").trim());
    fs::create_dir_all(&cache_dir).map_err(|error| format!("Не удалось создать кэш Xray: {error}"))?;
    fs::set_permissions(&cache_dir, fs::Permissions::from_mode(0o700))
        .map_err(|error| format!("Не удалось защитить кэш Xray: {error}"))?;

    for name in ["xray", "geoip.dat", "geosite.dat"] {
        let source = source_dir.join(name);
        let target = cache_dir.join(name);
        if !source.is_file() { return Err(format!("В AppImage отсутствует {name}")); }
        let same = target.is_file() && same_file_contents(&source, &target).unwrap_or(false);
        if !same { fs::copy(&source, &target).map_err(|error| format!("Не удалось подготовить {name}: {error}"))?; }
    }
    fs::set_permissions(cache_dir.join("xray"), fs::Permissions::from_mode(0o755))
        .map_err(|error| format!("Не удалось подготовить Xray: {error}"))?;

    let getcap = find_program(&["/usr/bin/getcap", "/usr/sbin/getcap", "getcap"]);
    let has_capability = getcap.as_ref().is_some_and(|program| {
        std::process::Command::new(program).arg("-n").arg(cache_dir.join("xray"))
            .output().is_ok_and(|output| output.status.success()
                && String::from_utf8_lossy(&output.stdout).contains("cap_net_admin=eip"))
    });
    if !has_capability {
        let pkexec = find_program(&["/usr/bin/pkexec", "/usr/local/bin/pkexec", "pkexec"])
            .ok_or("Для portable-подключения нужен polkit (pkexec)")?;
        let setcap = find_program(&["/usr/bin/setcap", "/usr/sbin/setcap", "setcap"])
            .ok_or("Не найдена утилита setcap (пакет libcap/libcap2-bin)")?;
        let status = std::process::Command::new(pkexec).arg(setcap)
            .arg("cap_net_admin+eip").arg(cache_dir.join("xray"))
            .status().map_err(|error| format!("Не удалось запросить права для Xray: {error}"))?;
        if !status.success() {
            return Err("Не удалось выдать Xray право CAP_NET_ADMIN. Проверьте авторизацию polkit и файловую систему кэша.".to_owned());
        }
    }
    Ok(cache_dir.join("xray"))
}

pub fn core_version() -> Option<String> {
    let output = std::process::Command::new(xray_path()).arg("version").output().ok()?;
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

pub fn probe_interface() -> Option<String> {
    use std::process::Command;

    let physical = |device: &str| device != "aether-xray"
        && !PathBuf::from("/sys/class/net").join(device).join("tun_flags").exists();
    // A VPN can add its own default route with a better metric than the LAN route.
    for family in ["-4", "-6"] {
        let routes = Command::new("ip").args([family, "-j", "route", "show", "default"])
            .output();
        let Ok(routes) = routes else { break; };
        let Ok(routes) = serde_json::from_slice::<Vec<serde_json::Value>>(&routes.stdout) else { continue; };
        if let Some(device) = routes.iter()
            .filter_map(|route| Some((route["dev"].as_str()?, route["metric"].as_u64().unwrap_or(0))))
            .filter(|(device, _)| physical(device))
            .min_by_key(|(_, metric)| *metric)
            .map(|(device, _)| device)
        {
            return Some(device.to_owned());
        }
    }

    let routes = fs::read_to_string("/proc/net/route").ok()?;
    routes.lines().skip(1).filter_map(|line| {
        let columns: Vec<_> = line.split_whitespace().collect();
        let [device, destination, _, flags, _, _, metric, mask, ..] = columns.as_slice() else { return None; };
        let up = u32::from_str_radix(flags, 16).ok()? & 1 != 0;
        (up && *destination == "00000000" && *mask == "00000000" && physical(device))
            .then(|| (metric.parse::<u64>().unwrap_or(u64::MAX), (*device).to_owned()))
    }).min_by_key(|(metric, _)| *metric).map(|(_, device)| device)
}

pub fn https_latency(uri: &str, interface: Option<&str>) -> Option<u128> {
    use serde_json::json;
    use std::net::{TcpListener, TcpStream};
    use std::process::Command;
    use std::time::Duration;

    if interface.is_none() && vpn::active_tunnel().is_some() {
        return None;
    }
    let mut outbound = vpn::node_outbound(uri).ok()?;
    if let Some(interface) = interface {
        outbound["streamSettings"]["sockopt"]["interface"] = json!(interface);
    }
    let listener = TcpListener::bind("127.0.0.1:0").ok()?;
    let address = listener.local_addr().ok()?;
    let config = Config::write(&json!({
        "log":{"loglevel":"error"},
        "inbounds":[{"listen":"127.0.0.1","port":address.port(),"protocol":"socks"}],
        "outbounds":[outbound],
    })).ok()?;
    let mut probe = Process::default();
    drop(listener);
    probe.start(xray_path().to_str()?, config.path().to_str()?).ok()?;

    let deadline = Instant::now() + Duration::from_secs(2);
    while TcpStream::connect_timeout(&address, Duration::from_millis(50)).is_err() {
        if Instant::now() >= deadline || probe.poll().ok()?["exited"].is_number() { return None; }
        std::thread::sleep(Duration::from_millis(20));
    }
    let response = curl_command().args([
        "--disable", "--silent", "--noproxy", "", "--proto", "=https",
        "--proxy", &format!("socks5h://{address}"), "--max-time", "8",
        "--max-filesize", "4096", "--output", "/dev/null",
        "--write-out", "%{http_code} %{time_starttransfer}",
        "https://www.cloudflare.com/cdn-cgi/trace",
    ]).output().ok()?;
    measured_latency(std::str::from_utf8(&response.stdout).ok()?, response.status.success())
}

fn measured_latency(output: &str, successful: bool) -> Option<u128> {
    let (status, seconds) = output.trim().split_once(' ')?;
    let seconds: f64 = seconds.parse().ok()?;
    if successful && status == "200" && seconds.is_finite() && seconds > 0.0 {
        Some((seconds * 1000.0).round().max(1.0) as u128)
    } else {
        None
    }
}

#[derive(Default)]
pub struct Connection {
    process: Process,
    config: Option<Config>,
    connected_at: Option<Instant>,
    active_uri: Option<String>,
    active_name: Option<String>,
    active_route: Option<String>,
    error: Option<String>,
}

impl Connection {
    pub fn owns_tunnel(&self) -> bool { self.process.running() }

    pub fn active_uri(&self) -> Option<&str> {
        self.active_uri.as_deref().filter(|_| self.owns_tunnel())
    }

    pub fn active_name(&self) -> Option<&str> { self.active_name.as_deref() }

    pub fn active_route(&self) -> Option<&str> { self.active_route.as_deref() }

    fn remember_profile(&mut self, node: &NodeDetails) {
        self.active_name = Some(node.name.clone());
        self.active_route = node.location.as_ref().map(|location| format!("{location} · {}", node.protocol));
    }

    pub fn switch(&mut self, node: &NodeDetails) -> Result<(), String> {
        if self.active_uri() == Some(node.connection_uri()) {
            self.remember_profile(node);
            return Ok(());
        }
        let (xray, config) = Self::prepare(node)?;
        self.stop();
        if let Err(error) = self.launch(node, xray, config) {
            self.fail(error.clone());
            return Err(error);
        }
        Ok(())
    }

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
        let (xray, config) = Self::prepare(node)?;
        self.launch(node, xray, config)
    }

    fn prepare(node: &NodeDetails) -> Result<(PathBuf, Config), String> {
        let xray = if std::env::var_os("APPIMAGE").is_some() {
            prepare_appimage_xray()?
        } else {
            xray_path()
        };
        if !xray.is_file() {
            return Err(format!("Ядро Xray не найдено: {}", xray.display()));
        }

        let preferences = Preferences::load()?;
        let public_ipv6 = fs::read_to_string("/proc/net/if_inet6").is_ok_and(|table| {
            table.lines().any(|line| {
                line.split_whitespace().next().is_some_and(|ip| ip.starts_with(['2', '3']))
            })
        });
        let prepared = vpn::prepare_connection(&node.uri, preferences.bypass_lan, preferences.bypass_ru, public_ipv6)?;
        let config = Config::write(&prepared["config"]).map_err(|error| error.to_string())?;
        Ok((xray, config))
    }

    fn launch(&mut self, node: &NodeDetails, xray: PathBuf, config: Config) -> Result<(), String> {
        if let Some(tunnel) = vpn::active_tunnel() {
            return Err(format!("Сначала отключи VPN с интерфейсом {tunnel}"));
        }
        let generation = self.process.connection("begin", 0)["generation"].as_u64()
            .ok_or("Не удалось начать подключение")?;
        let path = config.path();
        self.process.start_connection(generation, xray.to_str().ok_or("Некорректный путь к Xray")?, path.to_str().ok_or("Некорректный путь конфигурации")?)?;
        self.config = Some(config);
        self.active_uri = Some(node.connection_uri().to_owned());
        self.remember_profile(node);
        Ok(())
    }

    pub fn stop(&mut self) {
        let was_running = self.process.running();
        self.error = self.process.stop().err();
        if was_running { crate::logs::write("TUN", "Xray остановлен"); }
        self.config = None;
        self.active_uri = None;
        self.active_name = None;
        self.active_route = None;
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
    fn reports_only_successful_https_latency() {
        assert_eq!(measured_latency("200 0.748315", true), Some(748));
        assert_eq!(measured_latency("000 0.000000", false), None);
        assert_eq!(measured_latency("502 0.500000", true), None);
    }

    #[test]
    fn stopping_preview_does_not_claim_an_external_tunnel() {
        let mut connection = Connection::default();
        connection.stop();
        assert!(!connection.owns_tunnel());
        assert_eq!(connection.status(true).0, "Туннель Aether активен");
        assert_eq!(connection.status(false).0, "Готовы к подключению");
    }
}
