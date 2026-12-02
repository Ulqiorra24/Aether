use base64::{engine::general_purpose::STANDARD, Engine};
use serde_json::{json, Map, Value};
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::thread::{self, JoinHandle};
use std::time::Instant;
use url::Url;

const MAX_BODY: usize = 8 * 1024 * 1024;

/// Use the curl shipped beside the executable (as in AppImage), then PATH for
/// regular installations.
pub fn curl_command() -> Command {
    let bundled = std::env::current_exe().ok()
        .and_then(|exe| exe.parent().map(|parent| parent.join("curl")))
        .filter(|path| path.is_file());
    match bundled {
        Some(path) => Command::new(path),
        None => Command::new("curl"),
    }
}

pub struct Request {
    child: Child,
    stdout: Option<JoinHandle<Vec<u8>>>,
    stderr: Option<JoinHandle<Vec<u8>>>,
    follow_redirects: bool,
    started: Instant,
    download: Option<Download>,
}

struct Download {
    archive: PathBuf,
    headers: PathBuf,
    complete: bool,
}

impl Download {
    fn create(path: &Path) -> std::io::Result<(Self, File)> {
        let file = OpenOptions::new().write(true).create_new(true).mode(0o600).open(path)?;
        let headers = path.with_extension("headers");
        if let Err(error) = OpenOptions::new().write(true).create_new(true).mode(0o600).open(&headers) {
            let _ = fs::remove_file(path);
            return Err(error);
        }
        Ok((Self { archive: path.to_owned(), headers, complete: false }, file))
    }

    fn response(&self) -> Option<Value> {
        let headers = fs::read(&self.headers).ok()?;
        response(&headers, true).ok()
    }

    fn progress(&self) -> Value {
        let received = fs::metadata(&self.archive).map(|meta| meta.len()).unwrap_or(0);
        let total = self.response().and_then(|response| {
            if response["status"].as_u64() != Some(200) { return None; }
            response["headers"]["content-length"].as_str()?.parse::<u64>().ok()
        }).unwrap_or(0);
        json!({"received": received, "total": total})
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        let _ = fs::remove_file(&self.headers);
        if !self.complete { let _ = fs::remove_file(&self.archive); }
    }
}

fn capture(stream: impl Read + Send + 'static, limit: usize) -> JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut output = Vec::new();
        let _ = stream.take(limit as u64 + 1).read_to_end(&mut output);
        output
    })
}

fn option(config: &mut String, key: &str, value: &str) {
    config.push_str(key);
    config.push_str(" = \"");
    for ch in value.chars() {
        match ch {
            '\\' => config.push_str("\\\\"),
            '"' => config.push_str("\\\""),
            '\n' => config.push_str("\\n"),
            '\r' => config.push_str("\\r"),
            '\t' => config.push_str("\\t"),
            '\u{b}' => config.push_str("\\v"),
            _ => config.push(ch),
        }
    }
    config.push_str("\"\n");
}

fn build_config(input: &Value) -> Result<String, String> {
    let url = Url::parse(input["url"].as_str().unwrap_or_default())
        .map_err(|_| "Некорректный HTTP-адрес")?;
    if !matches!(url.scheme(), "http" | "https") || url.host().is_none() ||
        !url.username().is_empty() || url.password().is_some()
    {
        return Err("Адрес должен быть HTTP(S) без учётных данных".into());
    }
    let method = input["method"].as_str().unwrap_or("GET");
    if !matches!(method, "GET" | "HEAD" | "POST" | "PUT" | "PATCH" | "DELETE") {
        return Err("Неподдерживаемый HTTP-метод".into());
    }
    let mut config = String::new();
    option(&mut config, "url", url.as_str());
    if method == "HEAD" {
        config.push_str("head\n");
    } else {
        option(&mut config, "request", method);
        if input["downloadPath"].is_null() {
            option(&mut config, "max-filesize", &MAX_BODY.to_string());
        }
    }
    if matches!(method, "GET" | "HEAD") && input["followRedirects"].as_bool() == Some(true) {
        config.push_str("location\n");
        option(&mut config, "max-redirs", "10");
        option(&mut config, "proto-redir", if url.scheme() == "https" { "=https" } else { "=http,https" });
    }
    let timeout_ms = input["timeoutMs"].as_u64().unwrap_or(15_000).clamp(1, 180_000);
    option(&mut config, "max-time", &format!("{}.{:03}", timeout_ms / 1000, timeout_ms % 1000));
    if let Some(headers) = input["headers"].as_object() {
        for (name, value) in headers {
            let value = value.as_str().ok_or("Некорректное HTTP-значение заголовка")?;
            if name.is_empty() || !name.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
                || value.chars().any(char::is_control)
            {
                return Err("Некорректный HTTP-заголовок".into());
            }
            option(&mut config, "header", &format!("{name}: {value}"));
        }
    }
    if let Some(body) = input["body"].as_str() {
        if body.len() > MAX_BODY || body.contains('\0') {
            return Err("Некорректное тело HTTP-запроса".into());
        }
        option(&mut config, "data-raw", body);
    }
    Ok(config)
}

impl Request {
    pub fn start(input: &Value) -> Result<Self, String> {
        let mut config = build_config(input)?;
        let mut cmd = curl_command();
        cmd.args(["--disable", "--silent", "--show-error", "--suppress-connect-headers",
                  "--proto", "=http,https", "--config", "-"]);
        let download = if let Some(path) = input["downloadPath"].as_str() {
            let path = Path::new(path);
            if !path.is_absolute() || input["method"].as_str().unwrap_or("GET") != "GET" {
                return Err("Некорректный путь или метод загрузки".into());
            }
            let (download, file) = Download::create(path).map_err(|error| error.to_string())?;
            option(&mut config, "dump-header", &download.headers.to_string_lossy());
            cmd.stdout(Stdio::from(file));
            Some(download)
        } else {
            cmd.arg("--include").stdout(Stdio::piped());
            None
        };
        let mut child = cmd.stdin(Stdio::piped()).stderr(Stdio::piped())
            .spawn().map_err(|error| {
                if error.kind() == std::io::ErrorKind::NotFound {
                    "Не найден curl. Установите пакет curl и повторите попытку".to_owned()
                } else {
                    error.to_string()
                }
            })?;
        let mut stdin = child.stdin.take().unwrap();
        let stdout = child.stdout.take().map(|stdout| capture(stdout, MAX_BODY + 128 * 1024));
        let stderr = capture(child.stderr.take().unwrap(), 4096);
        thread::spawn(move || { let _ = stdin.write_all(config.as_bytes()); });
        Ok(Self {
            child, stdout, stderr: Some(stderr), download,
            started: Instant::now(),
            follow_redirects: matches!(input["method"].as_str().unwrap_or("GET"), "GET" | "HEAD")
                && input["followRedirects"].as_bool() == Some(true),
        })
    }

    pub fn progress(&self) -> Option<Value> {
        self.download.as_ref().map(Download::progress)
    }

    pub fn poll(&mut self) -> Result<Option<Value>, String> {
        let Some(status) = self.child.try_wait().map_err(|error| error.to_string())? else {
            return Ok(None);
        };
        let Some(stderr) = self.stderr.take() else { return Ok(None); };
        let stderr = stderr.join().unwrap_or_default();
        if let Some(download) = &mut self.download {
            let code = download.response().and_then(|r| r["status"].as_u64()).unwrap_or(0);
            let progress = download.progress();
            download.complete = status.success() && code == 200 && progress["received"].as_u64().unwrap_or(0) > 0;
            return Ok(Some(json!({
                "status": code, "downloaded": download.complete, "progress": progress,
                "error": String::from_utf8_lossy(&stderr).trim(),
                "timeout": status.code() == Some(28),
            })));
        }
        let stdout = self.stdout.take().unwrap().join().map_err(|_| "Не удалось прочитать HTTP-ответ")?;
        if !status.success() {
            return Ok(Some(json!({
                "error": String::from_utf8_lossy(&stderr).trim(),
                "code": status.code(), "timeout": status.code() == Some(28),
            })));
        }
        let mut response = response(&stdout, self.follow_redirects)?;
        response["elapsedMs"] = json!(self.started.elapsed().as_millis() as u64);
        Ok(Some(response))
    }

    pub fn cancel(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
        if let Some(reader) = self.stdout.take() { let _ = reader.join(); }
        if let Some(reader) = self.stderr.take() { let _ = reader.join(); }
        self.download.take();
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        self.cancel();
    }
}

fn response(mut bytes: &[u8], follow_redirects: bool) -> Result<Value, String> {
    loop {
        let end = bytes.windows(4).position(|window| window == b"\r\n\r\n")
            .ok_or("Отсутствуют заголовки HTTP-ответа")?;
        let text = String::from_utf8_lossy(&bytes[..end]);
        let mut lines = text.lines();
        let status = lines.next().and_then(|line| line.split_whitespace().nth(1))
            .and_then(|status| status.parse::<u16>().ok()).ok_or("Некорректный HTTP-статус")?;
        bytes = &bytes[end + 4..];
        if ((100..200).contains(&status) && status != 101)
            || (follow_redirects && matches!(status, 301 | 302 | 303 | 307 | 308)
                && bytes.starts_with(b"HTTP/"))
        {
            continue;
        }
        if bytes.len() > MAX_BODY { return Err("HTTP-ответ превышает допустимый размер".into()); }
        let mut headers = Map::new();
        for (name, value) in lines.filter_map(|line| line.split_once(':')) {
            headers.insert(name.to_ascii_lowercase(), json!(value.trim()));
        }
        return Ok(json!({"status": status, "headers": headers, "bodyBase64": STANDARD.encode(bytes)}));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{net::TcpListener, time::{Duration, Instant}};

    #[test]
    fn streams_archive_and_removes_partial_file_on_cancel() {
        let directory = std::env::temp_dir().join(format!("aether-http-download-{}", std::process::id()));
        fs::create_dir(&directory).unwrap();
        let path = directory.join("update.tar.gz");
        for cancel in [true, false] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let mut request = Request::start(&json!({
                "url": format!("http://{addr}/archive"), "downloadPath": path, "timeoutMs": 3000,
            })).unwrap();
            let (mut server, _) = listener.accept().unwrap();
            server.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut wire = [0; 1024];
            assert!(server.read(&mut wire).unwrap() > 0);
            server.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 8192\r\nConnection: close\r\n\r\n").unwrap();
            server.write_all(&[0xff; 4096]).unwrap();
            let deadline = Instant::now() + Duration::from_secs(2);
            loop {
                let progress = request.progress().unwrap();
                if progress["received"] == 4096 {
                    assert_eq!(progress["total"], 8192);
                    break;
                }
                assert!(Instant::now() < deadline, "{progress}");
                thread::sleep(Duration::from_millis(10));
            }
            if cancel {
                request.cancel();
                assert!(!path.exists());
                assert!(!path.with_extension("headers").exists());
                continue;
            }
            server.write_all(&[0; 4096]).unwrap();
            loop {
                if let Some(result) = request.poll().unwrap() {
                    assert_eq!(result["downloaded"], true, "{result}");
                    break;
                }
                assert!(Instant::now() < deadline);
                thread::sleep(Duration::from_millis(10));
            }
            drop(request);
            let archive = fs::read(&path).unwrap();
            assert_eq!(archive, [&[0xff; 4096][..], &[0; 4096][..]].concat());
            assert!(!path.with_extension("headers").exists());
        }
        fs::remove_dir_all(directory).unwrap();
    }

    #[test]
    fn head_probe_handles_redirect_to_large_archive_without_downloading_it() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            for (path, reply) in [
                ("/mirror", "HTTP/1.1 302 Found\r\nLocation: /archive\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"),
                ("/archive", "HTTP/1.1 200 OK\r\nContent-Length: 20000000\r\nConnection: close\r\n\r\n"),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
                let mut wire = [0; 1024];
                let size = stream.read(&mut wire).unwrap();
                assert!(String::from_utf8_lossy(&wire[..size]).starts_with(&format!("HEAD {path} ")));
                stream.write_all(reply.as_bytes()).unwrap();
            }
        });
        let mut request = Request::start(&json!({
            "url": format!("http://{addr}/mirror"), "method": "HEAD",
            "followRedirects": true, "timeoutMs": 2000,
        })).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(result) = request.poll().unwrap() {
                assert_eq!(result["status"], 200, "{result}");
                assert_eq!(result["bodyBase64"], "");
                assert!(result["elapsedMs"].is_number());
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        server.join().unwrap();
    }

    #[test]
    fn times_out_and_cancels_stalled_requests() {
        for cancel in [false, true] {
            let listener = TcpListener::bind("127.0.0.1:0").unwrap();
            let addr = listener.local_addr().unwrap();
            let mut request = Request::start(&json!({
                "url": format!("http://{addr}/"), "timeoutMs": if cancel { 10_000 } else { 150 }
            })).unwrap();
            let (mut server, _) = listener.accept().unwrap();
            server.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut wire = [0; 1024];
            assert!(server.read(&mut wire).unwrap() > 0);
            if cancel {
                request.cancel();
                assert_eq!(server.read(&mut wire).unwrap(), 0);
                assert!(request.poll().unwrap().is_none());
            } else {
                let deadline = Instant::now() + Duration::from_secs(2);
                loop {
                    if let Some(result) = request.poll().unwrap() {
                        assert_eq!(result["timeout"], true);
                        break;
                    }
                    assert!(Instant::now() < deadline);
                    thread::sleep(Duration::from_millis(10));
                }
            }
        }
    }

    #[test]
    fn sends_json_post_body_without_changing_escaped_characters() {
        use std::io::{BufRead, BufReader};

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let body = json!({"password": "test\\pass\n\"слово\""}).to_string();
        let expected = body.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            stream.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
            let mut reader = BufReader::new(&mut stream);
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            assert!(line.starts_with("POST /login "));
            let mut size = 0;
            loop {
                line.clear();
                assert_ne!(reader.read_line(&mut line).unwrap(), 0);
                if line == "\r\n" { break; }
                if let Some(value) = line.to_ascii_lowercase().strip_prefix("content-length:") {
                    size = value.trim().parse().unwrap();
                }
            }
            let mut actual = vec![0; size];
            reader.read_exact(&mut actual).unwrap();
            assert_eq!(actual, expected.as_bytes());
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\nConnection: close\r\n\r\n{}").unwrap();
        });
        let mut request = Request::start(&json!({
            "url": format!("http://{addr}/login"), "method": "POST", "body": body,
            "headers": {"Content-Type": "application/json"}, "timeoutMs": 2000,
        })).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        loop {
            if let Some(result) = request.poll().unwrap() {
                assert_eq!(result["status"], 200);
                break;
            }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        }
        server.join().unwrap();
    }

    #[test]
    fn returns_http_error_status_headers_and_body() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let server = thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut wire = [0; 1024];
            let _ = stream.read(&mut wire);
            stream.write_all(b"HTTP/1.1 403 Forbidden\r\nContent-Length: 6\r\nX-Test: value\r\nConnection: close\r\n\r\ndenied").unwrap();
        });
        let mut request = Request::start(&json!({"url": format!("http://{addr}/"), "timeoutMs": 2000})).unwrap();
        let deadline = Instant::now() + Duration::from_secs(3);
        let result = loop {
            if let Some(result) = request.poll().unwrap() { break result; }
            assert!(Instant::now() < deadline);
            thread::sleep(Duration::from_millis(10));
        };
        server.join().unwrap();
        assert_eq!(result["status"], 403);
        assert_eq!(result["headers"]["x-test"], "value");
        assert_eq!(result["bodyBase64"], STANDARD.encode("denied"));
    }
}
