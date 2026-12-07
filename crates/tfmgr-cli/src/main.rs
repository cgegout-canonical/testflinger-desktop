//! `tfmgr` CLI entrypoint.

use anyhow::Result;

#[tokio::main]
async fn main() -> Result<()> {
    println!("tfmgr {}", env!("CARGO_PKG_VERSION"));
    Ok(())
}
