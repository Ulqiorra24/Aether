use serde_json::{json, Value};
use std::fs;

fn rate(bytes: u64, elapsed_ms: i64) -> String {
    let value = bytes as f64 * 1_000.0 / elapsed_ms as f64;
    if value >= 1_048_576.0 {
        format!("{:.1} МБ/с", value / 1_048_576.0)
    } else if value >= 1_024.0 {
        format!("{:.1} КБ/с", value / 1_024.0)
    } else {
        format!("{value:.0} Б/с")
    }
}

fn sample(previous_rx: u64, previous_tx: u64, rx: u64, tx: u64, elapsed: i64) -> Value {
    let valid_delta = elapsed > 0 && rx >= previous_rx && tx >= previous_tx;
    let (down, up) = if valid_delta {
        (rate(rx - previous_rx, elapsed), rate(tx - previous_tx, elapsed))
    } else {
        ("0 Б/с".to_owned(), "0 Б/с".to_owned())
    };
    json!({"present":true,"rx":rx.to_string(),"tx":tx.to_string(),"down":down,"up":up})
}

pub fn read(previous_rx: u64, previous_tx: u64, elapsed: i64) -> Value {
    let counter = |name| {
        fs::read_to_string(format!("/sys/class/net/aether-xray/statistics/{name}_bytes"))
            .ok()?.trim().parse::<u64>().ok()
    };
    match (counter("rx"), counter("tx")) {
        (Some(rx), Some(tx)) => sample(previous_rx, previous_tx, rx, tx, elapsed),
        _ => json!({"present":false,"down":"0 Б/с","up":"0 Б/с"}),
    }
}

pub fn uptime(seconds: i64) -> String {
    format!("{:02}:{:02}:{:02}", seconds / 3600, seconds % 3600 / 60, seconds % 60)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_throughput_and_handles_counter_reset() {
        let measured = sample(0, 0, 2048, 10, 1000);
        assert_eq!(measured["down"], "2.0 КБ/с");
        assert_eq!(measured["up"], "10 Б/с");
        assert_eq!(sample(100, 100, 2, 3, 1000)["down"], "0 Б/с");
        assert_eq!(uptime(3661), "01:01:01");
    }
}
