use serde_json::{json, Value};
use std::fs;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;

pub struct Task(Receiver<Result<Value, String>>);

impl Task {
    pub fn start(input: Value) -> Self {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || { let _ = sender.send(run(&input)); });
        Self(receiver)
    }

    pub fn poll(&self) -> Result<Option<Value>, String> {
        match self.0.try_recv() {
            Ok(result) => result.map(Some),
            Err(TryRecvError::Empty) => Ok(None),
            Err(TryRecvError::Disconnected) => Err("Операция обновления завершилась без результата".into()),
        }
    }
}

fn path<'a>(input: &'a Value, field: &str) -> Result<&'a Path, String> {
    let path = Path::new(input[field].as_str().unwrap_or_default());
    if !path.is_absolute() {
        return Err("Некорректный путь обновления".into());
    }
    Ok(path)
}

fn run(input: &Value) -> Result<Value, String> {
    match input["stage"].as_str() {
        Some("check") => check_release(input["current"].as_str().unwrap_or_default()),
        Some("extract") => {
            let root = unpack(path(input, "archive")?, path(input, "destination")?)?;
            let prebuilt = root.join("build/aether");
            let executable = fs::metadata(&prebuilt)
                .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0);
            let ready = executable && Command::new("/usr/bin/timeout")
                .args(["--kill-after=1s", "3s"]).arg(&prebuilt).arg("--build-toolkit")
                .stdin(Stdio::null()).stderr(Stdio::null()).output()
                .is_ok_and(|output| output.status.success() && output.stdout == b"GTK4\n");
            if !ready && !root.join("ui/Cargo.toml").is_file() {
                return Err("В релизе нет GTK-сборки Aether или её исходников".into());
            }
            Ok(json!({"root": root, "needsBuild": !ready}))
        }
        Some("build") => {
            let root = path(input, "root")?;
            let result = execute(Command::new("/bin/sh").arg(root.join("bin/build")).current_dir(root))?;
            if !result["ok"].as_bool().unwrap_or(false) {
                return Err(format!("Ошибка сборки обновления: {}", result["details"].as_str().unwrap_or("")));
            }
            Ok(json!({}))
        }
        Some("install") => {
            let root = path(input, "root")?;
            execute(Command::new("/usr/bin/pkexec").arg("/opt/aether/bin/aether")
                .arg("--apply-update").arg(root))
        }
        Some("install-deb") => {
            let package = path(input, "package")?;
            execute(Command::new("/usr/bin/pkexec").arg("/opt/aether/bin/aether")
                .arg("--apply-deb-update").arg(package)
                .arg(input["version"].as_str().unwrap_or_default()))
        }
        _ => Err("Неизвестная операция обновления".into()),
    }
}

/// Apply a previously validated release archive to the existing system install.
/// This entry point is called through pkexec by the running GUI updater.
pub fn apply_privileged(root: &Path) -> Result<(), String> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("Установка обновления требует прав администратора".into());
    }
    let root = root.canonicalize().map_err(|error| error.to_string())?;
    let bindir = Path::new("/opt/aether/bin");
    let share = Path::new("/opt/aether/share");
    let required = [
        (root.join("build/aether"), bindir.join("aether"), 0o755),
        (root.join("vendor/xray/xray"), bindir.join("xray"), 0o755),
        (root.join("vendor/xray/geoip.dat"), bindir.join("geoip.dat"), 0o644),
        (root.join("vendor/xray/geosite.dat"), bindir.join("geosite.dat"), 0o644),
        (root.join("vendor/xray/LICENSE"), share.join("xray-LICENSE"), 0o644),
        (root.join("desktop/aether-vpn.png"), share.join("aether-vpn.png"), 0o644),
        (root.join("desktop/aether-vpn.desktop"), PathBuf::from("/usr/share/applications/ru.mikaela.Aether.desktop"), 0o644),
    ];
    if !root.join("install.sh").is_file() {
        return Err("В архиве обновления отсутствует установочный пакет".into());
    }
    fs::create_dir_all(bindir).map_err(|error| error.to_string())?;
    fs::create_dir_all(share).map_err(|error| error.to_string())?;
    for (source, destination, mode) in required {
        let metadata = fs::symlink_metadata(&source).map_err(|_| format!("В архиве отсутствует файл {}", source.display()))?;
        if !metadata.file_type().is_file() {
            return Err(format!("Недопустимый файл в архиве: {}", source.display()));
        }
        let temporary = destination.with_extension("aether-update-tmp");
        fs::copy(&source, &temporary).map_err(|error| error.to_string())?;
        fs::set_permissions(&temporary, fs::Permissions::from_mode(mode)).map_err(|error| error.to_string())?;
        fs::rename(&temporary, &destination).map_err(|error| error.to_string())?;
    }
    let _ = Command::new("/usr/sbin/setcap").args(["cap_net_admin+eip", "/opt/aether/bin/xray"]).status();
    let _ = Command::new("/usr/bin/gtk-update-icon-cache").args(["-q", "-t", "-f", "/usr/share/icons/hicolor"]).status();
    let _ = Command::new("/usr/bin/update-desktop-database").args(["-q", "/usr/share/applications"]).status();
    Ok(())
}

/// Install a downloaded Debian package over the existing DEB-managed install.
pub fn apply_deb_privileged(package: &Path, expected_version: &str) -> Result<(), String> {
    if unsafe { libc::geteuid() } != 0 {
        return Err("Установка обновления требует прав администратора".into());
    }
    let metadata = fs::symlink_metadata(package).map_err(|error| error.to_string())?;
    if !metadata.file_type().is_file() || metadata.len() == 0 {
        return Err("Файл пакета обновления недоступен".into());
    }
    for (field, expected) in [("Package", "aether"), ("Architecture", "amd64")] {
        let output = Command::new("/usr/bin/dpkg-deb").arg("--field").arg(package)
            .arg(field)
            .output().map_err(|error| error.to_string())?;
        if !output.status.success() || String::from_utf8_lossy(&output.stdout).trim() != expected {
            return Err("Загруженный файл не является пакетом Aether для amd64".into());
        }
    }
    let output = Command::new("/usr/bin/dpkg-deb").arg("--field").arg(package).arg("Version")
        .output().map_err(|error| error.to_string())?;
    if !output.status.success() || String::from_utf8_lossy(&output.stdout).trim() != expected_version.trim_start_matches('v') {
        return Err("Версия скачанного DEB не совпадает с версией релиза".into());
    }
    execute(Command::new("/usr/bin/dpkg").arg("--install").arg(package))
        .and_then(|result| if result["ok"] == true { Ok(()) } else {
            Err(format!("Не удалось установить DEB: {}", result["details"].as_str().unwrap_or_default()))
        })
}

fn http_result(mut request: crate::http::Request) -> Result<Value, String> {
    loop {
        if let Some(result) = request.poll()? { return Ok(result); }
        thread::sleep(std::time::Duration::from_millis(25));
    }
}

fn release_json(url: &str, accept: &str) -> Result<Value, String> {
    use base64::{engine::general_purpose::STANDARD, Engine};
    let response = http_result(crate::http::Request::start(&json!({
        "url": url, "timeoutMs": 5000, "followRedirects": true,
        "headers": {"Accept": accept, "User-Agent": "Aether-Arch-Updater"},
    }))?)?;
    if response["status"].as_u64() != Some(200) {
        return Err("Не удалось получить сведения о релизе".into());
    }
    let bytes = STANDARD.decode(response["bodyBase64"].as_str().unwrap_or_default())
        .map_err(|error| error.to_string())?;
    serde_json::from_slice(&bytes).map_err(|error| error.to_string())
}

fn check_release(current: &str) -> Result<Value, String> {
    let deb = Path::new("/usr/share/aether/package-managed").is_file()
        && (Path::new("/var/lib/dpkg/info/aether.list").is_file()
            || fs::read_to_string("/usr/share/aether/package-managed").is_ok_and(|s| s.trim() == "deb"));
    let github_check = thread::spawn(move || release_json("https://api.github.com/repos/Ulqiorra24/Aether/releases/latest",
                              "application/vnd.github+json").and_then(|release| {
        let name_matches = |name: &str| if deb {
            name.starts_with("aether_") && name.ends_with("_amd64.deb")
        } else { name.ends_with(".tar.gz") };
        let asset = release["assets"].as_array().and_then(|assets| assets.iter().find(|asset|
            asset["name"].as_str().is_some_and(name_matches)));
        let url = asset.and_then(|asset| asset["browser_download_url"].as_str()).unwrap_or_default();
        let tag = release["tag_name"].as_str().unwrap_or_default();
        if tag.is_empty() || url.is_empty() { return Err("В релизе не найден пакет для этой установки".into()); }
        Ok(json!({"tag":tag,"githubUrl":url,"notes":release["body"].as_str().unwrap_or_default()}))
    }));
    let site_check = thread::spawn(move || release_json("https://app.mikaela-go.ru/api/release/arch", "application/json")
        .ok().and_then(|release| {
            let tag = release["tag"].as_str()?.trim();
            if tag.is_empty() { return None; }
            Some(json!({"tag":tag,"siteUrl": if deb { "https://app.mikaela-go.ru/download/deb" }
                else { "https://app.mikaela-go.ru/download/arch" }, "notes":release["release_notes"]}))
        }));
    let github = github_check.join().unwrap_or_else(|_| Err("Ошибка проверки GitHub".into())).ok();
    let site = site_check.join().unwrap_or(None);
    let (mut release, github_url, site_url) = match (github, site) {
        (Some(github), Some(site)) => {
            let site_is_newer = crate::app_data::transform("newer", &json!({"remote":site["tag"],"current":github["tag"]}))?["newer"] == true;
            if site_is_newer {
                (site.clone(), None, site["siteUrl"].as_str().map(str::to_owned))
            } else if github["tag"] == site["tag"] {
                (github.clone(), github["githubUrl"].as_str().map(str::to_owned), site["siteUrl"].as_str().map(str::to_owned))
            } else {
                (github.clone(), github["githubUrl"].as_str().map(str::to_owned), None)
            }
        }
        (Some(github), None) => (github.clone(), github["githubUrl"].as_str().map(str::to_owned), None),
        (None, Some(site)) => (site.clone(), None, site["siteUrl"].as_str().map(str::to_owned)),
        (None, None) => return Err("Не удалось получить сведения о релизе с сайта и GitHub".into()),
    };
    let available = crate::app_data::transform("newer", &json!({"remote": release["tag"], "current": current}))?["newer"] == true;
    release["available"] = json!(available);
    if !available { return Ok(release); }

    let probe = |url: &str| crate::http::Request::start(&json!({
        "url": url, "method": "HEAD", "timeoutMs": 3000, "followRedirects": true,
        "headers": {"User-Agent": "Aether-Arch-Updater"},
    }));
    let candidates: Vec<_> = [github_url, site_url].into_iter().flatten().collect();
    let mut timings = Vec::new();
    for url in &candidates {
        let elapsed = probe(url).and_then(http_result).ok()
            .filter(|result| (200..400).contains(&result["status"].as_u64().unwrap_or(0)))
            .and_then(|result| result["elapsedMs"].as_i64()).unwrap_or(-1);
        timings.push(elapsed);
    }
    let chosen = candidates.iter().zip(timings).filter(|(_, ms)| *ms >= 0)
        .min_by_key(|(_, ms)| *ms).map(|(url, _)| url.clone())
        .or_else(|| candidates.first().cloned()).unwrap_or_default();
    release["url"] = json!(chosen);
    Ok(release)
}

fn execute(command: &mut Command) -> Result<Value, String> {
    let mut child = command.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::piped())
        .spawn().map_err(|error| error.to_string())?;
    let mut stderr = child.stderr.take().unwrap();
    let mut details = Vec::new();
    let read = (&mut stderr).take(240).read_to_end(&mut details);
    let drained = std::io::copy(&mut stderr, &mut std::io::sink());
    let status = child.wait().map_err(|error| error.to_string())?;
    read.and(drained).map_err(|error| error.to_string())?;
    Ok(json!({
        "ok": status.success(), "code": status.code(),
        "details": String::from_utf8_lossy(&details).trim(),
    }))
}

fn validate_entries(archive: &Path, verbose: bool) -> Result<(), String> {
    let mut tar = Command::new("/usr/bin/tar")
        .arg(if verbose { "-tvzf" } else { "-tzf" }).arg(archive)
        .arg("--quoting-style=escape").env("LC_ALL", "C").env_remove("TAR_OPTIONS")
        .stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::null())
        .spawn().map_err(|error| error.to_string())?;
    let valid = BufReader::new(tar.stdout.take().unwrap()).lines().try_for_each(|line| {
        let line = line.map_err(|error| error.to_string())?;
        if verbose {
            if !line.starts_with(['-', 'd']) {
                return Err("Архив содержит ссылку или специальный файл".to_owned());
            }
        } else if line.is_empty() || line.contains('\\') || Path::new(&line).components().any(|part| {
            !matches!(part, Component::Normal(_) | Component::CurDir)
        }) {
            return Err("Архив содержит недопустимый путь".to_owned());
        }
        Ok(())
    });
    if valid.is_err() { let _ = tar.kill(); }
    let status = tar.wait().map_err(|error| error.to_string())?;
    valid?;
    if !status.success() { return Err("Не удалось прочитать архив обновления".into()); }
    Ok(())
}

fn unpack(archive: &Path, destination: &Path) -> Result<PathBuf, String> {
    validate_entries(archive, false)?;
    validate_entries(archive, true)?;
    fs::create_dir(destination).map_err(|error| error.to_string())?;
    let result = execute(Command::new("/usr/bin/tar").arg("-xzf").arg(archive)
        .args(["--no-same-owner", "--no-same-permissions", "-C"]).arg(destination)
        .env_remove("TAR_OPTIONS"))?;
    if !result["ok"].as_bool().unwrap_or(false) {
        return Err(format!("Ошибка распаковки архива: {}", result["details"].as_str().unwrap_or("")));
    }
    for root in [
        destination.join("aether"),
        destination.join("aether-arch-x86_64"),
        destination.to_owned(),
    ] {
        if root.join("install.sh").is_file() { return Ok(root); }
    }
    Err("В архиве не найден install.sh".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unpacks_a_release_and_rejects_a_symlink_archive() {
        let work = std::env::temp_dir().join(format!("aether-update-test-{}", std::process::id()));
        let source = work.join("source");
        let package = source.join("aether");
        fs::create_dir_all(&package).unwrap();
        fs::write(package.join("install.sh"), b"test").unwrap();
        fs::create_dir(package.join("ui")).unwrap();
        fs::write(package.join("ui/Cargo.toml"), b"[package]").unwrap();
        let archive = work.join("release.tar.gz");
        let create = || {
            assert!(Command::new("/usr/bin/tar").arg("-czf").arg(&archive)
                .arg("-C").arg(&source).arg("aether").status().unwrap().success());
        };
        create();
        let destination = work.join("package");
        let result = run(&json!({"stage":"extract", "archive":archive, "destination":destination})).unwrap();
        assert_eq!(result["root"], json!(destination.join("aether")));
        assert_eq!(result["needsBuild"], true);
        std::os::unix::fs::symlink("/outside", package.join("link")).unwrap();
        create();
        let rejected = work.join("rejected");
        assert!(unpack(&archive, &rejected).is_err());
        assert!(!rejected.exists());
        fs::remove_file(package.join("link")).unwrap();
        assert!(Command::new("/usr/bin/tar").arg("-czf").arg(&archive)
            .arg("--transform=s|^aether|../escape|").arg("-C").arg(&source).arg("aether")
            .status().unwrap().success());
        assert!(unpack(&archive, &rejected).unwrap_err().contains("недопустимый путь"));
        assert!(!rejected.exists());
        fs::remove_dir_all(work).unwrap();
    }
}
