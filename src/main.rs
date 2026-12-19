use std::process::ExitCode;

use inkbridge::config::ServerConfig;
use inkbridge::tablet::PointerDriver;

const USAGE: &str = "\
InkBridge — iPad Apple Pencil input bridge for Linux

Usage:
  inkbridge --bind <address:port> --origin <http-origin> \\
    [--pairing-ttl-seconds <15..600>]

DIAGNOSTIC ONLY: HTTP/WebSocket traffic is unencrypted. Do not use on shared
or untrusted networks; pairing does not protect credentials from interception.
Requires current-user access to /dev/uinput. Never changes permissions and
refuses to run as root.
";

#[tokio::main]
async fn main() -> ExitCode {
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("InkBridge: {error}");
            ExitCode::FAILURE
        }
    }
}

async fn run() -> Result<(), Box<dyn std::error::Error + Send + Sync>> {
    let Some(config) = ServerConfig::parse_from(std::env::args())? else {
        print!("{USAGE}");
        return Ok(());
    };

    if unsafe { libc::geteuid() } == 0 {
        return Err(
            "refusing to run as root; use an operator-managed least-privilege uinput ACL".into(),
        );
    }

    let pointer = PointerDriver::open().map_err(|error| {
        std::io::Error::new(
            error.kind(),
            format!("cannot create virtual pointer through /dev/uinput: {error}"),
        )
    })?;

    inkbridge::server::run(config, pointer).await
}
