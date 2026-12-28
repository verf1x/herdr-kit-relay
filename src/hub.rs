use axum::extract::ws::{CloseFrame, Message, WebSocket};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{
    io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    sync::mpsc,
    time::{interval, timeout},
};
use uuid::Uuid;

const LIMIT: usize = 16 * 1024 * 1024;
const WRITE: Duration = Duration::from_secs(5);
enum Event {
    Gateway(Value),
    Open(String, String, mpsc::Sender<Message>),
    Data(String, String),
    Close(String),
}
type Sender = mpsc::Sender<Event>;
#[derive(Clone, Default)]
pub struct Hub(Arc<Mutex<HashMap<String, Sender>>>);

fn valid(route: &str) -> bool {
    route.len() == 64
        && route
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn close(code: u16) -> Message {
    Message::Close(Some(CloseFrame {
        code,
        reason: "".into(),
    }))
}
impl Hub {
    pub async fn listen(self, listener: TcpListener) {
        while let Ok((socket, _)) = listener.accept().await {
            let hub = self.clone();
            tokio::spawn(async move {
                let (tx, rx) = mpsc::channel(8);
                let _ = hub.link(socket, &tx, rx).await;
                hub.0.lock().unwrap().retain(|_, s| !s.same_channel(&tx));
            });
        }
    }
    // A single task orders registrations, phone events and writes to this SSH stream.
    async fn link(
        &self,
        socket: TcpStream,
        tx: &Sender,
        mut rx: mpsc::Receiver<Event>,
    ) -> Option<()> {
        let (reader, mut writer) = socket.into_split();
        let mut reader = BufReader::new(reader);
        let mut line = Vec::new();
        let mut phones = HashMap::<String, mpsc::Sender<Message>>::new();
        let mut host = String::new();
        let mut offer = None;
        let idle = tokio::time::sleep(Duration::from_secs(65));
        tokio::pin!(idle);
        loop {
            let mut bounded = (&mut reader).take((LIMIT + 1 - line.len()) as u64);
            let event = tokio::select! {
                _ = &mut idle => return None,
                n = bounded.read_until(b'\n', &mut line) => {
                    if n.ok()? == 0 || line.last() != Some(&b'\n') { return None }
                    let frame = serde_json::from_slice(&line).ok()?;
                    line.clear();
                    idle.as_mut().reset(tokio::time::Instant::now() + Duration::from_secs(65));
                    Event::Gateway(frame)
                }
                event = rx.recv() => event?,
            };
            let frame = match event {
                Event::Gateway(f) => {
                    if host.is_empty() || f.get("offer").is_some() {
                        let route = f["route"].as_str()?;
                        if !valid(route) {
                            return None;
                        }
                        if host.is_empty() && f.get("v").is_none() {
                            host = format!("v1:{route}");
                            let mut routes = self.0.lock().unwrap();
                            if routes.contains_key(&host) {
                                return None;
                            }
                            routes.insert(host.clone(), tx.clone());
                            continue;
                        }
                        if f["v"] != 2 {
                            return None;
                        }
                        let key = format!("v2:{route}");
                        if !host.is_empty() && key != host {
                            return None;
                        }
                        let next = match f.get("offer")? {
                            Value::Null => None,
                            Value::String(r) if valid(r) && r != route => Some(format!("v2:{r}")),
                            _ => return None,
                        };
                        let mut routes = self.0.lock().unwrap();
                        if [&key]
                            .into_iter()
                            .chain(next.iter())
                            .any(|k| routes.get(k).is_some_and(|s| !s.same_channel(tx)))
                        {
                            return None;
                        }
                        if let Some(old) = offer.take() {
                            routes.remove(&old);
                        }
                        host = key;
                        offer = next;
                        for k in [&host].into_iter().chain(offer.iter()) {
                            routes.insert(k.clone(), tx.clone());
                        }
                        json!({"registered":true,"offer":f["offer"]})
                    } else if f["ping"] == true {
                        json!({"pong":true})
                    } else {
                        let id = f["session"].as_str()?;
                        let Some(phone) = phones.get(id) else {
                            continue;
                        };
                        // Legacy gateways send true instead of a numeric close code.
                        if f["close"] == true || f["close"].is_u64() {
                            let code = f["close"].as_u64().unwrap_or(4010);
                            let _ = phone.try_send(close(match code {
                                4001 | 4003 | 4009 => code as u16,
                                _ => 4010,
                            }));
                            phones.remove(id);
                            continue;
                        }
                        if phone
                            .try_send(Message::text(f["data"].as_str()?.to_owned()))
                            .is_ok()
                        {
                            continue;
                        }
                        phones.remove(id);
                        json!({"session":id,"close":true})
                    }
                }

                Event::Open(id, key, phone) => {
                    if host != key && offer.as_ref() != Some(&key) {
                        continue;
                    }
                    if phones.len() >= 24 {
                        let _ = phone.try_send(close(4009));
                        continue;
                    }
                    phones.insert(id.clone(), phone);
                    if let Some(route) = key.strip_prefix("v2:") {
                        json!({"session":id,"open":true,"route":route})
                    } else {
                        json!({"session":id,"open":true})
                    }
                }
                Event::Data(id, text) => {
                    if !phones.contains_key(&id) {
                        continue;
                    }
                    json!({"session":id,"data":text})
                }
                Event::Close(id) => {
                    if phones.remove(&id).is_none() {
                        continue;
                    }
                    json!({"session":id,"close":true})
                }
            };
            let mut bytes = serde_json::to_vec(&frame).ok()?;
            if bytes.len() > LIMIT {
                return None;
            }
            bytes.push(b'\n');
            timeout(WRITE, writer.write_all(&bytes)).await.ok()?.ok()?;
        }
    }
    pub async fn phone(self, mut ws: WebSocket) {
        let Some(Ok(Message::Text(first))) = timeout(Duration::from_secs(10), ws.recv())
            .await
            .ok()
            .flatten()
        else {
            return;
        };
        if first.len() > 128 {
            let _ = ws.send(close(4001)).await;
            return;
        }
        let managed = first.starts_with("v2:");
        let key = if managed {
            first.to_string()
        } else {
            format!("v1:{:x}", Sha256::digest(first.as_bytes()))
        };
        let found = self.0.lock().unwrap().get(&key).cloned();
        let Some(tx) = found else {
            let _ = ws.send(close(if managed { 4010 } else { 4001 })).await;
            return;
        };
        let id = Uuid::new_v4().to_string();
        let (out, mut rx) = mpsc::channel(4);
        if tx.try_send(Event::Open(id.clone(), key, out)).is_err() {
            let _ = ws.send(close(4009)).await;
            return;
        }
        let mut ping = interval(Duration::from_secs(25));
        ping.tick().await;
        let mut alive = true;
        loop {
            let msg = tokio::select! {
                m = rx.recv() => m.unwrap_or_else(||close(4010)),
                _ = ping.tick() => {
                    if !alive { break }
                    alive = false;
                    Message::Ping(Default::default())
                }
                incoming = ws.recv() => match incoming {
                    Some(Ok(Message::Text(data))) => {
                        // JSON escaping can expand an otherwise legal WebSocket frame.
                        if data.len() > LIMIT / 6 - 128
                            && serde_json::to_vec(data.as_str()).map_or(true, |v| v.len() + 128 > LIMIT)
                        {
                            break
                        }
                        if tx.try_send(Event::Data(id.clone(), data.to_string())).is_err() { break }
                        continue
                    }
                    Some(Ok(Message::Ping(_))) => continue,
                    Some(Ok(Message::Pong(_))) => { alive = true; continue }
                    _ => break
                }
            };
            let done = matches!(msg, Message::Close(_));
            if !matches!(timeout(WRITE, ws.send(msg)).await, Ok(Ok(()))) || done {
                break;
            }
        }
        drop(rx);
        let _ = tx.send(Event::Close(id)).await;
    }
}
