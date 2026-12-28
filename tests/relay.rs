use serde_json::{Value, json};
use std::{
    io::{BufRead, BufReader, Write},
    net::TcpStream,
    process::{Child, Command, Stdio},
    time::Duration,
};
use tungstenite::{Message, WebSocket, client, client::IntoClientRequest};
struct Relay(Child);
impl Drop for Relay {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}
fn start() -> Relay {
    let site = std::env::temp_dir().join("relay-test-site");
    std::fs::create_dir_all(&site).unwrap();
    std::fs::write(site.join("index.html"), "shop").unwrap();
    let mut child = Relay(
        Command::new(env!("CARGO_BIN_EXE_herdr-relay"))
            .arg("https://site.example")
            .arg(site)
            .env("RELAY_HTTP", "28741")
            .env("RELAY_UPLINK", "28740")
            .stderr(Stdio::piped())
            .spawn()
            .unwrap(),
    );
    let mut line = String::new();
    BufReader::new(child.0.stderr.take().unwrap())
        .read_line(&mut line)
        .unwrap();
    assert!(line.contains("listening"), "{line}");
    child
}
fn stream(port: u16) -> TcpStream {
    let s = TcpStream::connect(("127.0.0.1", port)).unwrap();
    s.set_read_timeout(Some(Duration::from_secs(3))).unwrap();
    s
}
fn phone(key: &str) -> WebSocket<TcpStream> {
    let mut req = "ws://site.example/socket".into_client_request().unwrap();
    req.headers_mut()
        .insert("origin", "https://site.example".parse().unwrap());
    let (mut ws, _) = client(req, stream(28741)).unwrap();
    ws.send(Message::text(key.to_owned())).unwrap();
    ws
}
type Link = BufReader<TcpStream>;
fn recv(s: &mut Link) -> Value {
    let mut line = String::new();
    s.read_line(&mut line).unwrap();
    serde_json::from_str(&line).unwrap()
}
fn send(s: &mut Link, v: Value) {
    writeln!(s.get_mut(), "{v}").unwrap();
}
fn register(key: &str, offer: Value) -> Link {
    let mut s = BufReader::new(stream(28740));
    send(&mut s, json!({"v":2,"route":key,"offer":offer}));
    assert_eq!(recv(&mut s), json!({"registered":true,"offer":offer}));
    s
}

#[test]
fn separate_computers_and_offers() {
    let _relay = start();
    let mut req = "ws://site.example/socket".into_client_request().unwrap();
    req.headers_mut()
        .insert("origin", "https://other.example".parse().unwrap());
    assert!(client(req, stream(28741)).is_err());
    let a = "a".repeat(64);
    let b = "b".repeat(64);
    let c = "c".repeat(64);
    let mut shop = register(&a, json!(c));
    let mut site = register(&b, Value::Null);
    let mut first = phone(&format!("v2:{a}"));
    let one = recv(&mut shop);
    assert_eq!(one["route"], a);
    let mut second = phone(&format!("v2:{b}"));
    let two = recv(&mut site);
    let mut pair = phone(&format!("v2:{c}"));
    let three = recv(&mut shop);
    assert_eq!(three["route"], c);
    send(&mut site, json!({"session":one["session"],"data":"wrong"}));
    send(&mut site, json!({"ping":true}));
    assert_eq!(recv(&mut site)["pong"], true);
    for (s, open, ws, text) in [
        (&mut shop, &one, &mut first, "first"),
        (&mut site, &two, &mut second, "second"),
    ] {
        assert_eq!(open["open"], true);
        ws.send(Message::text("opaque")).unwrap();
        assert_eq!(recv(s), json!({"session":open["session"],"data":"opaque"}));
        send(s, json!({"session":open["session"],"data":text}));
        assert_eq!(ws.read().unwrap(), Message::text(text));
    }
    send(&mut shop, json!({"session":three["session"],"close":4003}));
    assert!(matches!(pair.read().unwrap(),Message::Close(Some(f)) if u16::from(f.code)==4003));

    send(&mut shop, json!({"v":2,"route":a,"offer":null}));
    assert_eq!(recv(&mut shop), json!({"registered":true,"offer":null}));
    assert!(
        matches!(phone(&format!("v2:{c}")).read().unwrap(),Message::Close(Some(f)) if u16::from(f.code)==4010)
    );
    let mut malformed = phone(&format!("v2:{a}"));
    let _open = recv(&mut shop);
    malformed
        .send(Message::text("\0".repeat(3 * 1024 * 1024)))
        .unwrap();
    let gone = recv(&mut shop);
    assert_eq!(gone["close"], true);
    send(&mut shop, json!({"ping":true}));
    assert_eq!(recv(&mut shop)["pong"], true);
    drop(site);
    assert!(matches!(second.read().unwrap(),Message::Close(Some(f)) if u16::from(f.code)==4010));

    drop(_relay);
    let _restart = start();
    assert!(
        matches!(phone(&format!("v2:{a}")).read().unwrap(),Message::Close(Some(f)) if u16::from(f.code)==4010)
    );
    let mut new_shop = register(&a, Value::Null);
    let _again = phone(&format!("v2:{a}"));
    assert_eq!(recv(&mut new_shop)["route"], a);

    let mut legacy = BufReader::new(stream(28740));
    send(
        &mut legacy,
        json!({"route":"ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}),
    );
    send(&mut legacy, json!({"ping":true}));
    assert_eq!(recv(&mut legacy)["pong"], true);
    let mut old = phone("abc");
    let open = recv(&mut legacy);
    assert_eq!(open["open"], true);
    assert!(open.get("route").is_none());

    let mut other = phone("abc");
    let second = recv(&mut legacy);
    send(&mut legacy, json!({"session":open["session"],"close":true}));
    assert!(matches!(old.read().unwrap(),Message::Close(Some(f)) if u16::from(f.code)==4010));
    send(
        &mut legacy,
        json!({"session":second["session"],"data":"still open"}),
    );
    assert_eq!(other.read().unwrap(), Message::text("still open"));
}
