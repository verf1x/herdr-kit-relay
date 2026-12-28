mod hub;
use axum::{
    Router,
    extract::Request,
    http::StatusCode,
    middleware::{self, Next},
    response::{IntoResponse, Response},
};
use axum::{
    extract::{State, WebSocketUpgrade},
    routing::get,
};
use std::{env, io, path::PathBuf};
use tokio::net::TcpListener;
use tower_http::services::ServeDir;

fn port(key: &str, default: u16) -> u16 {
    env::var(key)
        .map(|p| p.parse().expect("Invalid port"))
        .unwrap_or(default)
}

#[tokio::main]
async fn main() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let origin = args.next().expect("Expected HTTPS origin");
    if origin == "--version" {
        println!("{}", env!("CARGO_PKG_VERSION"));
        return Ok(());
    }
    let host = origin
        .strip_prefix("https://")
        .filter(|h| {
            !h.is_empty()
                && h.bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b".-:".contains(&b))
        })
        .expect("Expected HTTPS origin")
        .to_owned();
    let site = PathBuf::from(args.next().expect("Expected PWA directory")).canonicalize()?;
    std::fs::File::open(site.join("index.html"))?;
    let csp = format!(
        "default-src 'self'; img-src 'self' blob:; connect-src 'self' wss://{host}; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
    );
    let hub = hub::Hub::default();
    let app = Router::new()
        .route(
            "/socket",
            get(
                |State(hub): State<hub::Hub>, ws: WebSocketUpgrade| async move {
                    ws.max_message_size(8 * 1024 * 1024)
                        .on_upgrade(move |socket| hub.phone(socket))
                },
            ),
        )
        .with_state(hub.clone())
        .fallback_service(ServeDir::new(site))
        .layer(middleware::from_fn(move |req: Request, next: Next| {
            let host = host.clone();
            let origin = origin.clone();
            let csp = csp.clone();
            async move {
                if req.headers().get("host").is_none_or(|h| h != host.as_str())
                    || (req.uri().path() == "/socket"
                        && (req.uri().query().is_some()
                            || req
                                .headers()
                                .get("origin")
                                .is_none_or(|h| h != origin.as_str())))
                {
                    return StatusCode::NOT_FOUND.into_response();
                }
                let mut res: Response = next.run(req).await;
                for (k, v) in [
                    ("cache-control", "no-cache"),
                    ("x-content-type-options", "nosniff"),
                    ("referrer-policy", "no-referrer"),
                    ("content-security-policy", &csp),
                ] {
                    res.headers_mut().insert(k, v.parse().unwrap());
                }
                res
            }
        }));
    let http = TcpListener::bind(("127.0.0.1", port("RELAY_HTTP", 8741))).await?;
    let uplink = TcpListener::bind(("127.0.0.1", port("RELAY_UPLINK", 18740))).await?;
    tokio::spawn(hub.listen(uplink));
    eprintln!("Relay listening on {}", http.local_addr()?);
    axum::serve(http, app).await
}
