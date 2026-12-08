//! Measures the engine against an existing archive.
//!
//!     cargo run --release -p zs-engine --example bench -- ARCHIVE [--extract]
//!
//! The output is one `key=value` line per phase so `ci/bench.sh` can
//! collect it into a table.  Peak memory is the process high-water mark,
//! which is what matters for a one-shot job like this.

use std::path::PathBuf;
use std::time::Instant;

use zs_engine::args::{ExtractRequest, ListRequest};
use zs_engine::job::{CancelToken, Engine};

fn peak_rss_kb() -> u64 {
    let Ok(status) = std::fs::read_to_string("/proc/self/status") else {
        return 0;
    };
    for line in status.lines() {
        if let Some(rest) = line.strip_prefix("VmHWM:") {
            if let Some(value) = rest.split_whitespace().next() {
                return value.parse().unwrap_or(0);
            }
        }
    }
    0
}

fn main() {
    let mut args = std::env::args().skip(1);
    let archive = PathBuf::from(args.next().unwrap_or_else(|| {
        eprintln!("usage: bench ARCHIVE [--extract]");
        std::process::exit(2);
    }));
    let extract = args.any(|arg| arg == "--extract");

    let engine = Engine::detect().unwrap_or_else(|error| {
        eprintln!("bench: no 7-Zip engine: {error}");
        std::process::exit(2);
    });

    let started = Instant::now();
    let entries = engine
        .list(&ListRequest::new(&archive))
        .unwrap_or_else(|error| {
            eprintln!("bench: list failed: {error}");
            std::process::exit(1);
        });
    println!(
        "list_ms={} entries={} rss_kb={}",
        started.elapsed().as_millis(),
        entries.len(),
        peak_rss_kb()
    );

    if !extract {
        return;
    }

    let target = std::env::temp_dir().join(format!("zs-bench-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&target);
    let request = ExtractRequest::new(&archive, &target);
    let started = Instant::now();
    let report = engine
        .extract(&request, &mut |_| {}, &CancelToken::new())
        .unwrap_or_else(|error| {
            eprintln!("bench: extract failed: {error}");
            let _ = std::fs::remove_dir_all(&target);
            std::process::exit(1);
        });
    println!(
        "extract_ms={} exit={} rss_kb={}",
        started.elapsed().as_millis(),
        report.output.exit_code,
        peak_rss_kb()
    );
    let _ = std::fs::remove_dir_all(&target);
}
