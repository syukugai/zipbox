//! Prints what the engine makes of a given archive.
//!
//!     cargo run -p zs-engine --example probe -- <archive> [password]

use zs_engine::args::ListRequest;
use zs_engine::job::Engine;

fn main() {
    let mut args = std::env::args().skip(1);
    let path = args.next().expect("usage: probe <archive> [password]");
    let password = args.next().unwrap_or_default();

    let engine = Engine::detect().expect("no engine");
    println!("engine: {}", engine.path().display());

    let mut request = ListRequest::new(&path);
    request.password = password;
    match engine.list(&request) {
        Ok(entries) => {
            println!("entries: {}", entries.len());
            for entry in entries.iter().take(10) {
                println!("  {} ({} bytes)", entry.path, entry.size);
            }
        }
        Err(error) => println!(
            "error: {error:?}\n  password related: {}",
            error.is_password_related()
        ),
    }
}
