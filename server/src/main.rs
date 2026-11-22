//! The binary: read the settings, open the database, serve.
//!
//! Everything interesting is in the library (`lib.rs`); this file only wires
//! it to a socket. It never takes flags — the six `OST_*`/`BIND_ADDR`
//! settings in `settings.rs` are the whole configuration.

use std::net::SocketAddr;

use openscreentime_server::{router, settings::Settings, state::App};

#[tokio::main]
async fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            tracing_subscriber::EnvFilter::try_from_default_env().unwrap_or_else(|_| "info".into()),
        )
        .init();

    let settings = match Settings::from_env() {
        Ok(s) => s,
        Err(e) => {
            eprintln!("openscreentime-server: {e}");
            std::process::exit(2);
        }
    };
    let bind = settings.bind_addr.clone();
    let app = match App::start(settings).await {
        Ok(a) => a,
        Err(e) => {
            eprintln!("openscreentime-server: {e}");
            std::process::exit(1);
        }
    };

    let listener = tokio::net::TcpListener::bind(&bind)
        .await
        .unwrap_or_else(|e| panic!("can't listen on {bind}: {e}"));
    tracing::info!("listening on {bind}");
    // Connect info gives the rate limiter the caller's address.
    let service = router::router(app).into_make_service_with_connect_info::<SocketAddr>();
    axum::serve(listener, service)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .expect("server error");
}
