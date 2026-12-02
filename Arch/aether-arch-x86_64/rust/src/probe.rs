use serde_json::{json, Value};
use std::io;
use std::process::{Child, Command, Output, Stdio};

pub struct Probe {
    child: Option<Child>,
}

impl Probe {
    pub fn start() -> io::Result<Self> {
        let child = Command::new("/usr/bin/curl")
            .args([
                "--disable", "--silent", "--show-error", "--noproxy", "",
                "--proxy", "socks5h://127.0.0.1:20808", "--proto", "=https",
                "--max-time", "12", "--max-filesize", "4096",
                "--write-out", "\n%{http_code}", "https://www.cloudflare.com/cdn-cgi/trace",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()?;
        Ok(Self { child: Some(child) })
    }

    pub fn poll(&mut self) -> io::Result<Option<Value>> {
        let Some(child) = &mut self.child else {
            return Ok(None);
        };
        if child.try_wait()?.is_none() {
            return Ok(None);
        }
        let output = self.child.take().unwrap().wait_with_output()?;
        Ok(Some(result(output)))
    }
}

impl Drop for Probe {
    fn drop(&mut self) {
        if let Some(mut child) = self.child.take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn check(stdout: &str, exit_ok: bool) -> (u16, bool) {
    let (body, status) = stdout.rsplit_once('\n').unwrap_or(("", ""));
    let status = status.parse().unwrap_or(0);
    let has_ip = body.lines().any(|line| {
        line.strip_prefix("ip=")
            .is_some_and(|ip| ip.trim().parse::<std::net::IpAddr>().is_ok())
    });
    (status, exit_ok && status == 200 && has_ip)
}

fn result(output: Output) -> Value {
    let (status, ok) = check(&String::from_utf8_lossy(&output.stdout), output.status.success());
    let stderr = String::from_utf8_lossy(&output.stderr);
    let details = if ok {
        ""
    } else if stderr.trim().is_empty() {
        "Проверка не получила HTTP 200 с IP-адресом"
    } else {
        stderr.trim()
    };
    json!({"ok": ok, "status": status, "code": output.status.code(), "details": details})
}

#[cfg(test)]
#[test]
fn accepts_only_a_successful_https_response_with_an_ip() {
    assert_eq!(check("ip=192.0.2.1\n200", true), (200, true));
    assert_eq!(check("ip=2001:db8::1\n200", true), (200, true));
    assert_eq!(check("ip=192.0.2.1\n403", true), (403, false));
    assert_eq!(check("ip=invalid\n200", true), (200, false));
    assert_eq!(check("ip=192.0.2.1\n200", false), (200, false));
}
