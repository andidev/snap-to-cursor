//! A test phone: pairs through `/pair/key`, then talks to `/api/*` the way the phone page does
//! (the wire format is in `src/phone_auth.rs`): sealed requests, sealed answers, a MAC'd event
//! stream whose every event is sealed.

use std::sync::atomic::{AtomicI64, Ordering};
use std::time::{Duration, SystemTime};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use rand::Rng;
use reqwest::Method;
use serde_json::{json, Value};
use snaptocursor::phone_crypto::{
    aad, derive_phone_key, mac, open, proof, seal_raw, Envelope, KeyPair,
};

pub fn b64(bytes: &[u8]) -> String {
    URL_SAFE_NO_PAD.encode(bytes)
}

pub fn now_ms() -> u64 {
    SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// 16 random bytes, base64url: a request nonce.
pub fn fresh_nonce() -> String {
    let mut n = [0u8; 16];
    rand::rng().fill_bytes(&mut n);
    b64(&n)
}

/// A paired phone.
pub struct PhoneClient {
    pub base: String,
    pub id: String,
    pub key: [u8; 32],
    /// What the phone adds to its own clock to get the computer's: the phone page keeps this
    /// from the last `time_ms` it was told.
    offset_ms: AtomicI64,
    http: reqwest::Client,
}

/// An answer to a sealed request: its status, and its body opened (or as sent, when the
/// computer did not seal it).
#[derive(Debug)]
pub struct Answer {
    pub status: u16,
    pub sealed: bool,
    pub body: Vec<u8>,
}

impl Answer {
    pub fn json(&self) -> Value {
        serde_json::from_slice(&self.body)
            .unwrap_or_else(|e| panic!("{e}: {:?}", String::from_utf8_lossy(&self.body)))
    }

    /// A refusal from the auth layer: `reason`, plain.
    pub fn reason(&self) -> String {
        assert!(!self.sealed, "auth refusals are not sealed");
        self.json()["reason"]
            .as_str()
            .unwrap_or_default()
            .to_string()
    }
}

/// How a request carries its body.
pub enum Body {
    /// No body: `X-Seal` seals the empty body.
    None,
    /// JSON, sealed as the request body.
    Json(Value),
    /// Raw bytes, sealed as the request body.
    Raw(Vec<u8>),
}

/// Plaintext bytes per upload piece; the last piece is shorter.
pub const PIECE_BYTES: usize = 4_194_304;

impl PhoneClient {
    /// Pairs a new phone by the QR code's `secret`.
    pub async fn pair(base: &str, secret: &str) -> PhoneClient {
        let phone = KeyPair::generate();
        let res = reqwest::Client::new()
            .post(format!("{base}/pair/key"))
            .json(&json!({
                "phone_pub": b64(&phone.public),
                "proof": b64(&proof(secret.as_bytes(), &phone.public)),
            }))
            .send()
            .await
            .unwrap();
        assert_eq!(res.status(), 200, "pairing");
        let v: Value = res.json().await.unwrap();
        let mac_pub: [u8; 32] = URL_SAFE_NO_PAD
            .decode(v["mac_pub"].as_str().unwrap())
            .unwrap()
            .try_into()
            .unwrap();
        let key = derive_phone_key(
            &phone.secret,
            &mac_pub,
            secret.as_bytes(),
            &phone.public,
            &mac_pub,
        )
        .unwrap();
        PhoneClient {
            base: base.to_string(),
            id: v["phone_id"].as_str().unwrap().to_string(),
            key,
            offset_ms: AtomicI64::new(0),
            http: reqwest::Client::new(),
        }
    }

    /// The computer's time as this phone believes it.
    pub fn time_ms(&self) -> u64 {
        (now_ms() as i64 + self.offset_ms.load(Ordering::SeqCst)) as u64
    }

    /// Makes this phone's clock `ms` off the computer's.
    pub fn set_clock_off(&self, ms: i64) {
        self.offset_ms.store(ms, Ordering::SeqCst);
    }

    /// Takes the computer's clock from a refusal, as the phone page does.
    fn adopt_time(&self, time_ms: u64) {
        self.offset_ms
            .store(time_ms as i64 - now_ms() as i64, Ordering::SeqCst);
    }

    /// The request as sent, with an explicit time and nonce (for replay and clock tests).
    pub fn build(
        &self,
        method: Method,
        path: &str,
        body: Body,
        time_ms: u64,
        nonce: &str,
    ) -> reqwest::RequestBuilder {
        let t = time_ms.to_string();
        let a = aad(&["req", method.as_str(), path, &t, nonce]);
        let req = self
            .http
            .request(method, format!("{}{path}", self.base))
            .header("X-Phone", &self.id)
            .header("X-Time", &t)
            .header("X-Nonce", nonce)
            .timeout(Duration::from_secs(10));
        match body {
            Body::None => req.header("X-Seal", b64(&seal_raw(&self.key, &a, b""))),
            Body::Json(v) => req
                .header("Content-Type", "application/octet-stream")
                .body(seal_raw(&self.key, &a, v.to_string().as_bytes())),
            Body::Raw(bytes) => req
                .header("Content-Type", "application/octet-stream")
                .body(seal_raw(&self.key, &a, &bytes)),
        }
    }

    /// `PUT /api/uploads/{id}/{n}` as sent, with an explicit time and nonce: the body is the
    /// piece sealed over `aad(["piece", id, n, last, time, nonce])`, with no `X-Seal`.
    pub fn build_piece(
        &self,
        upload_id: &str,
        n: usize,
        last: bool,
        bytes: &[u8],
        time_ms: u64,
        nonce: &str,
    ) -> reqwest::RequestBuilder {
        let t = time_ms.to_string();
        let a = aad(&[
            "piece",
            upload_id,
            &n.to_string(),
            if last { "1" } else { "0" },
            &t,
            nonce,
        ]);
        self.http
            .put(format!("{}/api/uploads/{upload_id}/{n}", self.base))
            .header("X-Phone", &self.id)
            .header("X-Time", &t)
            .header("X-Nonce", nonce)
            .header("Content-Type", "application/octet-stream")
            .timeout(Duration::from_secs(30))
            .body(seal_raw(&self.key, &a, bytes))
    }

    /// Sends piece `n` (its answer is never sealed).
    pub async fn put_piece(&self, upload_id: &str, n: usize, last: bool, bytes: &[u8]) -> Answer {
        let nonce = fresh_nonce();
        let req = self.build_piece(upload_id, n, last, bytes, self.time_ms(), &nonce);
        let path = format!("/api/uploads/{upload_id}/{n}");
        self.answer(req, &Method::PUT, &path, &nonce).await
    }

    /// `POST /api/uploads`: opens an upload; its answer carries `upload_id`.
    pub async fn create_upload(
        &self,
        name: &str,
        mime: &str,
        size: usize,
        request_id: Option<&str>,
    ) -> Answer {
        let mut body = json!({ "name": name, "type": mime, "size": size });
        if let Some(id) = request_id {
            body["request_id"] = json!(id);
        }
        self.send(Method::POST, "/api/uploads", Some(body)).await
    }

    /// Sends every piece of `bytes`, in `order` (piece numbers), for an open upload.
    pub async fn put_pieces(&self, upload_id: &str, bytes: &[u8], order: &[usize]) {
        let count = bytes.len().div_ceil(PIECE_BYTES);
        for &n in order {
            let piece = &bytes[n * PIECE_BYTES..((n + 1) * PIECE_BYTES).min(bytes.len())];
            let res = self.put_piece(upload_id, n, n + 1 == count, piece).await;
            assert_eq!(res.status, 204, "piece {n}: {res:?}");
        }
    }

    /// `POST /api/uploads/{id}/finish`.
    pub async fn finish_upload(&self, upload_id: &str) -> Answer {
        let path = format!("/api/uploads/{upload_id}/finish");
        self.send(Method::POST, &path, None).await
    }

    /// A whole upload, as the phone page sends a file: create, every piece in order, finish.
    /// Returns the first answer that isn't a success: create's refusal, or finish's answer.
    pub async fn upload(
        &self,
        name: &str,
        mime: &str,
        bytes: &[u8],
        request_id: Option<&str>,
    ) -> Answer {
        let created = self
            .create_upload(name, mime, bytes.len(), request_id)
            .await;
        if created.status != 200 {
            return created;
        }
        let v = created.json();
        assert_eq!(v["piece_bytes"], PIECE_BYTES, "{v}");
        let id = v["upload_id"].as_str().unwrap().to_string();
        let order: Vec<usize> = (0..bytes.len().div_ceil(PIECE_BYTES)).collect();
        self.put_pieces(&id, bytes, &order).await;
        self.finish_upload(&id).await
    }

    /// Sends a built request and opens its answer (sealed over `method`, `path`, `nonce`).
    pub async fn answer(
        &self,
        req: reqwest::RequestBuilder,
        method: &Method,
        path: &str,
        nonce: &str,
    ) -> Answer {
        self.read(req.send().await.unwrap(), method, path, nonce)
            .await
    }

    /// Opens the answer to a request sent with `method`, `path` and `nonce`.
    pub async fn read(
        &self,
        res: reqwest::Response,
        method: &Method,
        path: &str,
        nonce: &str,
    ) -> Answer {
        let status = res.status().as_u16();
        let raw = res.bytes().await.unwrap().to_vec();
        let resp_path = path.split('?').next().unwrap();
        let sealed = serde_json::from_slice::<Envelope>(&raw).ok();
        match sealed {
            Some(env) => {
                let a = aad(&["resp", method.as_str(), resp_path, nonce]);
                let body =
                    open(&self.key, &a, &env).expect("the answer opens with this phone's key");
                Answer {
                    status,
                    sealed: true,
                    body,
                }
            }
            None => Answer {
                status,
                sealed: false,
                body: raw,
            },
        }
    }

    /// One request at the phone's current idea of the time, with a fresh nonce.
    pub async fn send_once(&self, method: Method, path: &str, body: Body) -> Answer {
        let nonce = fresh_nonce();
        let req = self.build(method.clone(), path, body, self.time_ms(), &nonce);
        self.answer(req, &method, path, &nonce).await
    }

    /// As the phone page does: a request refused for its time takes the computer's time from
    /// the refusal and is sent again, once.
    pub async fn send(&self, method: Method, path: &str, body: Option<Value>) -> Answer {
        let make = || match &body {
            Some(v) => Body::Json(v.clone()),
            None => Body::None,
        };
        let first = self.send_once(method.clone(), path, make()).await;
        if first.status == 400 && !first.sealed && first.reason() == "stale_time" {
            self.adopt_time(first.json()["time_ms"].as_u64().unwrap());
            return self.send_once(method, path, make()).await;
        }
        first
    }

    pub async fn get(&self, path: &str) -> Answer {
        self.send(Method::GET, path, None).await
    }

    /// `/api/events` for this phone at `time_ms` with `nonce`, its MAC made with `key`.
    pub fn events_url_with(&self, key: &[u8; 32], time_ms: u64, nonce: &str) -> String {
        let t = time_ms.to_string();
        let m = mac(key, &aad(&["events", &self.id, &t, nonce]));
        format!(
            "{}/api/events?phone={}&time={t}&nonce={nonce}&mac={}",
            self.base,
            self.id,
            b64(&m)
        )
    }

    pub fn events_url(&self) -> String {
        self.events_url_with(&self.key, self.time_ms(), &fresh_nonce())
    }

    /// Opens the event stream; the caller checks the status.
    pub async fn open_events(&self) -> reqwest::Response {
        self.http.get(self.events_url()).send().await.unwrap()
    }

    /// An event as the phone page reads it: its `data:` is an envelope sealed for its name.
    pub fn open_event(&self, name: &str, data: &str) -> Value {
        let env: Envelope = serde_json::from_str(data)
            .unwrap_or_else(|e| panic!("{name} data is not an envelope ({e}): {data}"));
        let plain = open(&self.key, &aad(&["event", name]), &env)
            .unwrap_or_else(|| panic!("{name} does not open"));
        serde_json::from_slice(&plain).unwrap()
    }
}

/// Reads an SSE stream event by event.
pub struct Events {
    pub res: reqwest::Response,
    buf: String,
}

impl Events {
    pub fn new(res: reqwest::Response) -> Events {
        Events {
            res,
            buf: String::new(),
        }
    }

    /// The next event's name and raw `data:`, within `within`; None when the stream ended.
    pub async fn next_raw(&mut self, within: Duration) -> Option<(String, String)> {
        tokio::time::timeout(within, async {
            loop {
                if let Some(end) = self.buf.find("\n\n") {
                    let block: String = self.buf.drain(..end + 2).collect();
                    let mut name = String::from("message");
                    let mut data = String::new();
                    for line in block.lines() {
                        if let Some(n) = line.strip_prefix("event:") {
                            name = n.trim().to_string();
                        } else if let Some(d) = line.strip_prefix("data:") {
                            data.push_str(d.trim_start());
                        }
                    }
                    if data.is_empty() && name == "message" {
                        continue; // a comment or keep-alive
                    }
                    return Some((name, data));
                }
                match self.res.chunk().await {
                    Ok(Some(c)) => self.buf.push_str(&String::from_utf8_lossy(&c)),
                    Ok(None) | Err(_) => return None,
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("timed out waiting for an event; have {:?}", self.buf))
    }

    /// Events until one named `name` whose opened data satisfies `pred`; returns its data.
    pub async fn until(
        &mut self,
        phone: &PhoneClient,
        name: &str,
        within: Duration,
        mut pred: impl FnMut(&Value) -> bool,
    ) -> Value {
        let deadline = tokio::time::Instant::now() + within;
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            let (n, data) = self
                .next_raw(left)
                .await
                .unwrap_or_else(|| panic!("stream ended before {name}"));
            if n == name {
                let v = phone.open_event(&n, &data);
                if pred(&v) {
                    return v;
                }
            }
        }
    }

    /// Whether the stream ends within `within`.
    pub async fn ends_within(&mut self, within: Duration) -> bool {
        tokio::time::timeout(within, async {
            loop {
                match self.res.chunk().await {
                    Ok(Some(_)) => continue,
                    Ok(None) | Err(_) => return,
                }
            }
        })
        .await
        .is_ok()
    }
}
