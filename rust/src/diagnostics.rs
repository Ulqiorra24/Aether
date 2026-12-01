use regex_lite::Regex;
use std::fs::{self, DirBuilder, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::Path;
use std::sync::{LazyLock, Mutex};

const MAX_BYTES: u64 = 2 * 1024 * 1024;
static LOG_LOCK: Mutex<()> = Mutex::new(());
static URI: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r#"(?i)\b[a-z][a-z0-9+.-]*://[^\s"<>]+"#).unwrap()
});
static UUID: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"(?i)\b[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12}\b").unwrap()
});

pub fn append(runtime: &Path, timestamp: &str, message: &str) -> io::Result<()> {
    let _lock = LOG_LOCK.lock().unwrap_or_else(|error| error.into_inner());
    let directory = runtime.join("aether");
    match DirBuilder::new().mode(0o700).create(&directory) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => {}
        Err(error) => return Err(error),
    }
    if !fs::symlink_metadata(&directory)?.is_dir() {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid diagnostics directory"));
    }
    fs::set_permissions(&directory, Permissions::from_mode(0o700))?;

    let path = directory.join("connection-diagnostics.log");
    let backup = directory.join("connection-diagnostics.log.1");
    match fs::symlink_metadata(&path) {
        Ok(metadata) if metadata.is_file() => {
            fs::set_permissions(&path, Permissions::from_mode(0o600))?;
            if metadata.len() >= MAX_BYTES {
                fs::rename(&path, backup)?;
            }
        }
        Ok(_) => return Err(io::Error::new(io::ErrorKind::InvalidData, "invalid diagnostics file")),
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(error) => return Err(error),
    }

    let safe = URI.replace_all(message, "[URI hidden]");
    let safe = UUID.replace_all(&safe, "[UUID hidden]");
    let mut file = OpenOptions::new().append(true).create(true).mode(0o600).open(path)?;
    writeln!(file, "[{timestamp}] {safe}")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hides_sensitive_data_and_rotates_private_log() {
        let runtime = std::env::temp_dir().join(format!("aether-diagnostics-{}", std::process::id()));
        DirBuilder::new().mode(0o700).create(&runtime).unwrap();
        let result = (|| -> io::Result<()> {
            append(&runtime, "time", "vless://secret@example.test 12345678-abcd-1234-abcd-123456789abc")?;
            let directory = runtime.join("aether");
            let path = directory.join("connection-diagnostics.log");
            assert_eq!(fs::read_to_string(&path)?, "[time] [URI hidden] [UUID hidden]\n");
            assert_eq!(fs::metadata(&path)?.permissions().mode() & 0o777, 0o600);
            assert_eq!(fs::metadata(&directory)?.permissions().mode() & 0o777, 0o700);
            OpenOptions::new().write(true).open(&path)?.set_len(MAX_BYTES)?;
            append(&runtime, "time", "new event")?;
            assert_eq!(fs::read_to_string(&path)?, "[time] new event\n");
            assert_eq!(fs::metadata(directory.join("connection-diagnostics.log.1"))?.len(), MAX_BYTES);
            Ok(())
        })();
        fs::remove_dir_all(runtime).unwrap();
        result.unwrap();
    }
}
