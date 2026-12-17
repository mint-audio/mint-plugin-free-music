use free_music::{
    catalog::Catalog,
    server::{router, serve, Troubles},
};
use std::{future::Future, io, net::Ipv4Addr, path::PathBuf, process::ExitCode};
use tokio::net::TcpListener;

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
    let cache = std::env::var_os("MINT_PLUGIN_CACHE").map(PathBuf::from).filter(|folder| folder.is_absolute());
    let stop = told_to_stop()?;
    tokio::select! {
        result = serve(listener, router(Catalog::new(commercial, troubles.clone(), cache), token, troubles)) => result,
        () = stop => Ok(()),
    }
}

#[cfg(unix)]
fn told_to_stop() -> io::Result<impl Future<Output = ()>> {
    use tokio::signal::unix::{signal, SignalKind};
    let (mut stop, mut interrupt) = (signal(SignalKind::terminate())?, signal(SignalKind::interrupt())?);
    Ok(async move {
        tokio::select! {
            _ = stop.recv() => {}
            _ = interrupt.recv() => {}
        }
    })
}

#[cfg(not(unix))]
fn told_to_stop() -> io::Result<impl Future<Output = ()>> {
    Ok(async { drop(tokio::signal::ctrl_c().await) })
}
