use free_music::{
    catalog::Catalog,
    server::{router, serve, Troubles},
};
use std::{io, net::Ipv4Addr, process::ExitCode};
use tokio::{
    net::TcpListener,
    signal::unix::{signal, SignalKind},
};

#[tokio::main(worker_threads = 2)]
async fn main() -> ExitCode {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return ExitCode::SUCCESS;
    }
    match run().await {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("{error}");
            ExitCode::FAILURE
        }
    }
}

/// Mint's launcher says where to listen and which secret Mint will show.
async fn run() -> io::Result<()> {
    let given = |name: &str| std::env::var(name).ok().filter(|value| !value.is_empty()).ok_or_else(|| io::Error::other(format!("{name} is missing. Mint starts this program, see README.md")));
    let port = given("MINT_PLUGIN_PORT")?.parse::<u16>().map_err(|_| io::Error::other("MINT_PLUGIN_PORT is no port"))?;
    let token = given("MINT_PLUGIN_TOKEN")?;
    let commercial = std::env::var("MINT_COMMERCIAL").is_ok_and(|value| value == "true");

    let troubles = Troubles::default();
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, port)).await?;
    println!("Free music {} is ready{}", env!("CARGO_PKG_VERSION"), if commercial { ", without non-commercial licences" } else { "" });
    let (mut stop, mut interrupt) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
    tokio::select! {
        result = serve(listener, router(Catalog::new(commercial, troubles.clone()), token, troubles)) => result,
        _ = stop.recv() => Ok(()),
        _ = interrupt.recv() => Ok(()),
    }
}
