use super::{
    Client, Key, Removal,
    call::{Reason, Unreachable, dial},
    code::Code,
};
use anyhow::{Context, Result, ensure};
use ring::{hmac, pbkdf2};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::Value;
use std::{
    num::NonZeroU32,
    sync::{Arc, Mutex},
    time::{Duration, Instant},
};

pub(super) const PAIR_LIMIT: usize = 8192;
const TTL: Duration = Duration::from_secs(600);

struct Offer {
    text: String,
    key: hmac::Key,
    until: Instant,
    attempts: u8,
    reserved: bool,
}

/// All connections share the attempt budget. Only the proving TLS session can finish.
#[derive(Clone)]
pub struct Invitation(Arc<Mutex<Offer>>, Arc<tokio::sync::Notify>);

impl Invitation {
    pub fn new(port: u16, addresses: &[String]) -> Result<Self> {
        let (text, code) = Code::generate(port, addresses)?;
        Ok(Self(
            Arc::new(Mutex::new(Offer {
                text,
                key: derive(code.secret),
                until: Instant::now() + TTL,
                attempts: 5,
                reserved: false,
            })),
            Arc::new(tokio::sync::Notify::new()),
        ))
    }

    pub fn code(&self) -> String {
        self.0.lock().unwrap().text.clone()
    }

    pub fn active(&self) -> bool {
        let offer = self.0.lock().unwrap();
        offer.attempts > 0 && Instant::now() < offer.until
    }

    pub fn cancel(&self) {
        self.0.lock().unwrap().attempts = 0;
        self.1.notify_one();
    }

    pub(crate) async fn expired(&self) {
        let until = self.0.lock().unwrap().until;
        tokio::select! {
            _ = self.1.notified()=>{},
            _ = tokio::time::sleep_until(until.into())=>{},
        }
    }

    /// `reserve`: the pairing goes on with this connection, and no other one can use the code.
    pub(super) fn prove(
        &self,
        data: &[u8],
        local: &[u8],
        peer: &[u8],
        reserve: bool,
    ) -> Result<Vec<u8>, &'static str> {
        let mut offer = self.0.lock().unwrap();
        if offer.attempts == 0 || Instant::now() >= offer.until || offer.reserved {
            return Err("expired");
        }
        let verified = decode::<Typed>(data).is_ok_and(|proof| {
            hmac::verify(&offer.key, &binding(b"typed", local, peer), &proof.typed).is_ok()
        });
        if !verified {
            offer.attempts -= 1;
            if offer.attempts == 0 {
                self.1.notify_one();
            }
            return Err("wrong code");
        }
        offer.reserved = reserve;
        Ok(hmac::sign(&offer.key, &binding(b"shown", local, peer))
            .as_ref()
            .to_vec())
    }

    pub(super) fn consume(&self) -> bool {
        let mut offer = self.0.lock().unwrap();
        let valid = offer.reserved && offer.attempts > 0 && Instant::now() < offer.until;
        offer.attempts = 0;
        valid
    }
}

fn derive(secret: [u8; 8]) -> hmac::Key {
    let mut key = [0; 32];
    pbkdf2::derive(
        pbkdf2::PBKDF2_HMAC_SHA256,
        NonZeroU32::new(100_000).unwrap(),
        b"agentsDash pair 1",
        &secret,
        &mut key,
    );
    hmac::Key::new(hmac::HMAC_SHA256, &key)
}

fn binding(role: &[u8], shown: &[u8], typed: &[u8]) -> Vec<u8> {
    [role, shown, typed].concat()
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Typed {
    typed: Vec<u8>,
}

#[derive(Serialize, Deserialize)]
pub(super) struct Shown {
    pub shown: Vec<u8>,
    #[serde(default)]
    pub identity: Value,
    /// Set instead of `identity` for a removed key; whoever cannot prove the code
    /// cannot claim this, so the caller acts on it only after checking `shown`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub removed: Option<Removal>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Finish {
    pub identity: Value,
}

pub(super) fn encode(value: &impl Serialize) -> Result<Vec<u8>> {
    let bytes = serde_json::to_vec(value)?;
    ensure!(bytes.len() <= PAIR_LIMIT, "pairing message too large");
    let body = zstd::bulk::compress(&bytes, 3)?;
    ensure!(body.len() <= PAIR_LIMIT, "pairing message too large");
    Ok(body)
}

pub(super) fn decode<T: DeserializeOwned>(body: &[u8]) -> Result<T> {
    ensure!(body.len() <= PAIR_LIMIT, "pairing message too large");
    Ok(serde_json::from_slice(&zstd::bulk::decompress(
        body, PAIR_LIMIT,
    )?)?)
}

/// Created only after the showing side proves the code on this connection.
pub struct Pending {
    client: Client,
    identity: Value,
}

impl Pending {
    pub fn public(&self) -> &[u8] {
        self.client.public()
    }

    pub fn identity(&self) -> &Value {
        &self.identity
    }

    pub async fn finish(mut self, identity: Value) -> Result<()> {
        let ack = self.client.pair(encode(&Finish { identity })?).await?;
        ensure!(ack.is_empty(), "invalid pairing acknowledgment");
        Ok(())
    }
}

/// Without an open code the other computer lets no unknown key in, or does not even listen,
/// so it cannot report directly that the code is over.
fn closed(error: anyhow::Error) -> anyhow::Error {
    let refused = error.downcast_ref::<Unreachable>().is_some_and(|v| {
        let mut tried = v.tried.iter();
        tried.any(|(_, reason)| *reason == Reason::Refused)
    });
    if refused || error.is::<hyper::Error>() {
        return anyhow::anyhow!("expired");
    }
    error
}

pub async fn pair(key: &Key, text: &str) -> Result<Pending> {
    prove_peer(key, Code::parse(text)?).await
}

pub(super) async fn prove_peer(key: &Key, code: Code) -> Result<Pending> {
    let derive = tokio::task::spawn_blocking(move || derive(code.secret));
    let mut client = dial(key, None, &code.addresses, code.port)
        .await
        .map_err(closed)?;
    let key_material = derive.await.context("pairing interrupted")?;
    let typed = hmac::sign(
        &key_material,
        &binding(b"typed", client.public(), key.public()),
    );
    let body = client
        .pair(encode(&Typed {
            typed: typed.as_ref().to_vec(),
        })?)
        .await
        .map_err(closed)?;
    let shown: Shown = decode(&body)?;
    hmac::verify(
        &key_material,
        &binding(b"shown", client.public(), key.public()),
        &shown.shown,
    )
    .map_err(|_| anyhow::anyhow!("wrong code"))?;
    if let Some(removal) = shown.removed {
        return Err(removal.into());
    }
    Ok(Pending {
        client,
        identity: shown.identity,
    })
}
