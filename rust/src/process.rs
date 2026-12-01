use crate::probe::Probe;
use serde_json::{json, Value};
use std::collections::VecDeque;
use std::io::{BufRead, BufReader, Read};
use std::os::unix::process::ExitStatusExt;
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, Instant};

const SIGTERM: i32 = 15;
const MAX_OUTPUT: usize = 64 * 1024;

extern "C" {
    fn kill(pid: i32, signal: i32) -> i32;
}

#[derive(Default)]
struct Output {
    events: VecDeque<(bool, String)>,
    bytes: usize,
}

impl Output {
    fn push(&mut self, stderr: bool, mut line: String) {
        if line.len() > MAX_OUTPUT {
            let mut start = line.len() - MAX_OUTPUT;
            while !line.is_char_boundary(start) {
                start += 1;
            }
            line.drain(..start);
        }
        self.bytes += line.len();
        self.events.push_back((stderr, line));
        while self.bytes > MAX_OUTPUT || self.events.len() > 512 {
            if let Some((_, line)) = self.events.pop_front() {
                self.bytes -= line.len();
            }
        }
    }
}

struct Run {
    child: Child,
    output: Arc<Mutex<Output>>,
}

#[derive(Default)]
pub struct Process {
    run: Option<Run>,
    connection: Connection,
    probe: Option<(u64, Probe)>,
    probe_at: Option<Instant>,
}

#[derive(Default)]
struct Connection {
    state: ConnectionState,
    generation: u64,
}

#[derive(Default, PartialEq)]
enum ConnectionState {
    #[default]
    Disconnected,
    Connecting,
    Connected,
    Error,
}

impl Connection {
    fn apply(&mut self, event: &str, generation: u64) -> Value {
        use ConnectionState::*;

        let current = self.state == Connecting && self.generation == generation;
        let accepted = match event {
            "begin" if matches!(self.state, Disconnected | Error) => {
                self.generation += 1;
                self.state = Connecting;
                true
            }
            "current" => current,
            "verified" if current => {
                self.state = Connected;
                true
            }
            "failed" => {
                self.generation += 1;
                self.state = Error;
                true
            }
            "stop" => {
                self.generation += 1;
                self.state = Disconnected;
                true
            }
            _ => false,
        };

        let state = match self.state {
            Disconnected => "Disconnected",
            Connecting => "Connecting",
            Connected => "Connected",
            Error => "Error",
        };
        json!({"state": state, "generation": self.generation, "accepted": accepted})
    }
}

impl Process {
    pub fn connection(&mut self, event: &str, generation: u64) -> Value {
        self.connection.apply(event, generation)
    }
}

#[cfg(test)]
#[test]
fn stopped_probe_cannot_confirm_a_new_connection() {
    let mut connection = Connection::default();
    let first = connection.apply("begin", 0)["generation"].as_u64().unwrap();
    assert_eq!(connection.apply("begin", 0)["accepted"], false);
    assert_eq!(connection.apply("stop", 0)["state"], "Disconnected");
    let next = connection.apply("begin", 0)["generation"].as_u64().unwrap();
    assert_eq!(connection.apply("verified", first)["accepted"], false);
    assert_eq!(connection.apply("verified", next)["state"], "Connected");
    assert_eq!(connection.apply("failed", 0)["state"], "Error");
}

fn command(binary: &Path, config: &Path) -> Command {
    let mut cmd = Command::new(binary);
    cmd.arg("run").arg("-config").arg(config).stdin(Stdio::null());
    if let Some(dir) = binary.parent() {
        cmd.env("XRAY_LOCATION_ASSET", dir);
    }
    cmd
}

fn exited(status: ExitStatus) -> i32 {
    status.code().unwrap_or_else(|| 128 + status.signal().unwrap_or(0))
}

fn wait_until(child: &mut Child, timeout: Duration) -> std::io::Result<Option<ExitStatus>> {
    let deadline = Instant::now() + timeout;
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        thread::sleep(Duration::from_millis(20));
    }
}

fn capture(stream: impl Read + Send + 'static, stderr: bool, output: Arc<Mutex<Output>>) {
    thread::spawn(move || {
        let mut reader = BufReader::new(stream);
        let mut line = Vec::new();
        loop {
            line.clear();
            match reader.read_until(b'\n', &mut line) {
                Ok(0) | Err(_) => break,
                Ok(_) => {
                    let text = String::from_utf8_lossy(&line).into_owned();
                    if let Ok(mut log) = output.lock() {
                        log.push(stderr, text);
                    }
                }
            }
        }
    });
}

pub fn verify(binary: &str, config: &str) -> Result<Value, String> {
    let mut child = command(Path::new(binary), Path::new(config))
        .arg("-test").stdout(Stdio::null()).stderr(Stdio::piped())
        .spawn().map_err(|err| err.to_string())?;
    let output = Arc::new(Mutex::new(Output::default()));
    if let Some(stderr) = child.stderr.take() {
        capture(stderr, true, Arc::clone(&output));
    }
    match wait_until(&mut child, Duration::from_secs(5)) {
        Ok(Some(status)) if status.success() => Ok(json!({})),
        Ok(Some(status)) => {
            let details = output.lock().ok().and_then(|log| log.events.back().map(|(_, line)| line.trim().to_owned()));
            Err(details.filter(|line| !line.is_empty()).unwrap_or_else(|| format!("код {}", exited(status))))
        }
        result => {
            let _ = child.kill();
            let _ = child.wait();
            Err(result.err().map_or_else(|| "Истекло время проверки".to_owned(), |err| err.to_string()))
        }
    }
}

impl Process {
    pub fn start_connection(
        &mut self, generation: u64, binary: &str, config: &str,
    ) -> Result<Value, String> {
        if self.connection.state != ConnectionState::Connecting
            || self.connection.generation != generation
        {
            return Err("Попытка подключения уже завершена".to_owned());
        }
        verify(binary, config)
            .map_err(|error| format!("Xray отклонил конфигурацию: {error}"))?;
        self.start(binary, config)
            .map_err(|error| format!("Не удалось запустить Xray: {error}"))?;
        self.probe_at = Some(Instant::now() + Duration::from_millis(700));
        Ok(json!({}))
    }

    pub fn start(&mut self, binary: &str, config: &str) -> Result<Value, String> {
        if self.run.is_some() {
            return Err("Ядро уже запущено".to_owned());
        }
        let mut child = command(Path::new(binary), Path::new(config))
            .stdout(Stdio::piped()).stderr(Stdio::piped()).spawn()
            .map_err(|error| error.to_string())?;
        let output = Arc::new(Mutex::new(Output::default()));
        if let Some(stdout) = child.stdout.take() {
            capture(stdout, false, Arc::clone(&output));
        }
        if let Some(stderr) = child.stderr.take() {
            capture(stderr, true, Arc::clone(&output));
        }
        self.run = Some(Run {child, output});
        Ok(json!({}))
    }

    pub fn running(&self) -> bool {
        self.run.is_some()
    }

    pub fn poll(&mut self) -> Result<Value, String> {
        let Some(run) = &mut self.run else {
            return Ok(json!({"events":[]}));
        };
        let mut log = run.output.lock().map_err(|err| err.to_string())?;
        let events: Vec<_> = log.events.drain(..).map(|(stderr, line)| json!({"stderr":stderr,"text":line})).collect();
        log.bytes = 0;
        drop(log);
        let status = run.child.try_wait().map_err(|err| err.to_string())?;
        if let Some(status) = status {
            self.run.take();
            self.probe_at.take();
            self.probe.take();
            Ok(json!({"events":events,"exited":exited(status)}))
        } else {
            let mut result = json!({"events":events});
            if self.probe_at.is_some_and(|at| Instant::now() >= at) {
                self.probe_at.take();
                if self.connection.state == ConnectionState::Connecting {
                    let generation = self.connection.generation;
                    result["probeStarted"] = json!(true);
                    match Probe::start() {
                        Ok(probe) => self.probe = Some((generation, probe)),
                        Err(error) => result["probe"] = json!({
                            "generation": generation, "ok": false, "details": error.to_string(),
                        }),
                    }
                }
            }
            if let Some((generation, probe)) = &mut self.probe {
                let outcome = probe.poll().unwrap_or_else(|error| {
                    Some(json!({"ok": false, "status": 0, "details": error.to_string()}))
                });
                if let Some(mut outcome) = outcome {
                    outcome["generation"] = json!(generation);
                    result["probe"] = outcome;
                    self.probe.take();
                }
            }
            Ok(result)
        }
    }

    pub fn stop(&mut self) -> Result<Value, String> {
        self.connection.apply("stop", 0);
        self.probe_at.take();
        self.probe.take();
        let Some(mut run) = self.run.take() else {
            return Ok(json!({}));
        };
        if let Ok(Some(status)) = run.child.try_wait() {
            return Ok(json!({"exited":exited(status)}));
        }
        // The unreaped child still owns the PID, so the signal cannot hit a reused PID.
        unsafe { kill(run.child.id() as i32, SIGTERM) };
        match wait_until(&mut run.child, Duration::from_secs(3)) {
            Ok(Some(status)) => Ok(json!({"exited":exited(status)})),
            Ok(None) | Err(_) => {
                let _ = run.child.kill();
                let status = run.child.wait().map_err(|err| err.to_string())?;
                Ok(json!({"exited":exited(status)}))
            }
        }
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn missing_binary_does_not_mark_process_running() {
        let mut p = Process::default();
        assert!(p.start("/nonexistent/aether-xray", "/dev/null").is_err());
        assert!(!p.running());
    }

    #[test]
    fn rejected_config_never_starts_core_or_schedules_probe() {
        let mut process = Process::default();
        let generation = process.connection("begin", 0)["generation"].as_u64().unwrap();
        let error = process.start_connection(generation, "/usr/bin/false", "/dev/null").unwrap_err();
        assert!(error.starts_with("Xray отклонил конфигурацию"));
        assert!(!process.running());
        assert!(process.probe_at.is_none());
    }

    #[test]
    fn wait_and_reap_on_stop() {
        let mut child=Command::new("/usr/bin/sleep").arg("20").spawn().unwrap();
        assert!(wait_until(&mut child,Duration::from_millis(10)).unwrap().is_none());
        let run=Run { child, output: Arc::new(Mutex::new(Output::default())) };
        let mut p = Process { run: Some(run), connection: Connection::default(), probe: None, probe_at: None };
        assert!(p.stop().unwrap()["exited"].is_number());
        assert!(!p.running());
    }
}
