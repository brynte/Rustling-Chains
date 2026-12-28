//! Notifications to phones and browsers, by Web Push. The text is encrypted for
//! the device (RFC 8291), so that the push service in between cannot read it, and
//! the server signs with a key of its own (RFC 8292).

use crate::account::site;
use crate::admin::db_error;
use crate::error::GenericError;
use crate::notify::page_of;
use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes128Gcm, Nonce};
use base64::prelude::{Engine, BASE64_URL_SAFE_NO_PAD as BASE64};
use chrono::{Duration, Utc};
use entity::{notification, push_key, push_subscription};
use hkdf::Hkdf;
use log::{error, warn};
use p256::ecdsa::signature::Signer;
use p256::ecdsa::{Signature, SigningKey};
use p256::elliptic_curve::sec1::ToEncodedPoint;
use p256::{PublicKey, SecretKey};
use rand::rngs::OsRng;
use rand::RngCore;
use reqwest::{Client, StatusCode, Url};
use rocket_okapi::okapi::schemars::{self, JsonSchema};
use sea_orm::sea_query::{Expr, OnConflict};
use sea_orm::ActiveValue::{NotSet, Set};
use sea_orm::{ColumnTrait, ConnectionTrait, DatabaseConnection, EntityTrait, QueryFilter, QueryOrder};
use serde::Deserialize;
use sha2::Sha256;
use std::collections::HashMap;

type Result<T> = std::result::Result<T, GenericError>;

/// Those of Chrome, Firefox, Safari and Edge. The server sends to no others,
/// since the address comes from the user.
const SERVICES: [&str; 4] = [
    "fcm.googleapis.com",
    "push.services.mozilla.com",
    "push.apple.com",
    "notify.windows.com",
];
const MOST_DEVICES: usize = 10;
/// Older ones are not news.
const FRESH_MINUTES: i64 = 60;
const LOOK: std::time::Duration = std::time::Duration::from_secs(5);

#[derive(Deserialize, JsonSchema, Debug)]
pub struct Keys {
    p256dh: String,
    auth: String,
}

/// As a browser gives it.
#[derive(Deserialize, JsonSchema, Debug)]
pub struct Subscription {
    endpoint: String,
    keys: Keys,
}

fn is_known(endpoint: &str) -> bool {
    let Ok(url) = Url::parse(endpoint) else {
        return false;
    };
    let host = url.host_str().unwrap_or_default();
    url.scheme() == "https"
        && url.port().is_none()
        && url.username().is_empty()
        && SERVICES.iter().any(|s| {
            host.strip_suffix(s)
                .is_some_and(|before| before.is_empty() || before.ends_with('.'))
        })
}

fn device_key(p256dh: &str) -> Option<PublicKey> {
    PublicKey::from_sec1_bytes(&BASE64.decode(p256dh.trim_end_matches('=')).ok()?).ok()
}

fn secret(auth: &str) -> Option<Vec<u8>> {
    let bytes = BASE64.decode(auth.trim_end_matches('=')).ok()?;
    (bytes.len() == 16).then_some(bytes)
}

/// The server's key, made the first time.
async fn key(db: &impl ConnectionTrait) -> Result<SecretKey> {
    let broken = GenericError::UnknownError("The key for notifications could not be read");
    let find = || push_key::Entity::find_by_id(1).one(db);
    if find().await.map_err(db_error)?.is_none() {
        let new = SecretKey::random(&mut OsRng);
        push_key::Entity::insert(push_key::ActiveModel {
            id: Set(1),
            private_key: Set(BASE64.encode(new.to_bytes())),
        })
        // Another request may have been first
        .on_conflict(OnConflict::column(push_key::Column::Id).do_nothing().to_owned())
        .exec_without_returning(db)
        .await
        .map_err(db_error)?;
    }
    let Some(row) = find().await.map_err(db_error)? else {
        return Err(broken);
    };
    let bytes = BASE64.decode(row.private_key).unwrap_or_default();
    SecretKey::from_slice(&bytes).map_err(|_| broken)
}

fn encoded(key: &PublicKey) -> String {
    BASE64.encode(key.to_encoded_point(false).as_bytes())
}

pub async fn public_key(db: &impl ConnectionTrait) -> Result<String> {
    Ok(encoded(&key(db).await?.public_key()))
}

pub async fn subscribe(db: &impl ConnectionTrait, user: i32, new: Subscription) -> Result<()> {
    if new.endpoint.len() > 1_000 || !is_known(&new.endpoint) {
        return Err(GenericError::BadRequest(
            "Notifications cannot be sent to that browser",
        ));
    }
    if device_key(&new.keys.p256dh).is_none() || secret(&new.keys.auth).is_none() {
        return Err(GenericError::BadRequest("The browser gave no valid keys"));
    }
    push_subscription::Entity::insert(push_subscription::ActiveModel {
        id: NotSet,
        user_id: Set(user),
        endpoint: Set(new.endpoint),
        p256dh: Set(new.keys.p256dh),
        auth: Set(new.keys.auth),
        created_at: Set(Utc::now().fixed_offset()),
    })
    // Someone else has logged in on the same device
    .on_conflict(
        OnConflict::column(push_subscription::Column::Endpoint)
            .update_columns([
                push_subscription::Column::UserId,
                push_subscription::Column::P256dh,
                push_subscription::Column::Auth,
                push_subscription::Column::CreatedAt,
            ])
            .to_owned(),
    )
    .exec_without_returning(db)
    .await
    .map_err(db_error)?;
    let old: Vec<i32> = push_subscription::Entity::find()
        .filter(push_subscription::Column::UserId.eq(user))
        .order_by_desc(push_subscription::Column::CreatedAt)
        .all(db)
        .await
        .map_err(db_error)?
        .into_iter()
        .skip(MOST_DEVICES)
        .map(|s| s.id)
        .collect();
    push_subscription::Entity::delete_many()
        .filter(push_subscription::Column::Id.is_in(old))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

pub async fn unsubscribe(db: &impl ConnectionTrait, endpoint: &str) -> Result<()> {
    push_subscription::Entity::delete_many()
        .filter(push_subscription::Column::Endpoint.eq(endpoint))
        .exec(db)
        .await
        .map_err(db_error)?;
    Ok(())
}

fn expand<const N: usize>(salt: &[u8], input: &[u8], info: &[u8]) -> [u8; N] {
    let mut out = [0; N];
    Hkdf::<Sha256>::new(Some(salt), input)
        .expand(info, &mut out)
        .expect("Short enough for SHA-256");
    out
}

/// The body of the request, as in RFC 8291. `ours` and `salt` are used only once.
fn encrypt(
    text: &[u8],
    device: &PublicKey,
    auth: &[u8],
    ours: &SecretKey,
    salt: [u8; 16],
) -> Option<Vec<u8>> {
    let shared = p256::ecdh::diffie_hellman(ours.to_nonzero_scalar(), device.as_affine());
    let our_key = ours.public_key().to_encoded_point(false);
    let mut info = b"WebPush: info\0".to_vec();
    info.extend(device.to_encoded_point(false).as_bytes());
    info.extend(our_key.as_bytes());
    let input: [u8; 32] = expand(auth, shared.raw_secret_bytes(), &info);
    let key: [u8; 16] = expand(&salt, &input, b"Content-Encoding: aes128gcm\0");
    let nonce: [u8; 12] = expand(&salt, &input, b"Content-Encoding: nonce\0");
    let mut padded = text.to_vec();
    // The last, and only, record
    padded.push(2);
    let sealed = Aes128Gcm::new(&key.into())
        .encrypt(Nonce::from_slice(&nonce), &padded[..])
        .ok()?;
    let mut body = salt.to_vec();
    body.extend(4096_u32.to_be_bytes());
    body.push(our_key.as_bytes().len() as u8);
    body.extend(our_key.as_bytes());
    body.extend(sealed);
    Some(body)
}

/// Says to the push service who sends, for half a day.
fn authorization(endpoint: &Url, key: &SecretKey, contact: &str) -> String {
    let claims = serde_json::json!({
        "aud": endpoint.origin().ascii_serialization(),
        "exp": (Utc::now() + Duration::hours(12)).timestamp(),
        "sub": contact,
    });
    let head = BASE64.encode(r#"{"typ":"JWT","alg":"ES256"}"#);
    let signed = format!("{head}.{}", BASE64.encode(claims.to_string()));
    let signature: Signature = SigningKey::from(key).sign(signed.as_bytes());
    format!(
        "vapid t={signed}.{}, k={}",
        BASE64.encode(signature.to_bytes()),
        encoded(&key.public_key())
    )
}

/// False when the device does not want any more.
async fn send(
    client: &Client,
    key: &SecretKey,
    to: &push_subscription::Model,
    text: &str,
) -> std::result::Result<bool, String> {
    let (Some(device), Some(auth)) = (device_key(&to.p256dh), secret(&to.auth)) else {
        return Ok(false);
    };
    if !is_known(&to.endpoint) {
        return Ok(false);
    }
    let url = Url::parse(&to.endpoint).map_err(|e| e.to_string())?;
    let mut salt = [0; 16];
    OsRng.fill_bytes(&mut salt);
    let body = encrypt(
        text.as_bytes(),
        &device,
        &auth,
        &SecretKey::random(&mut OsRng),
        salt,
    )
    .ok_or("It could not be encrypted")?;
    let answer = client
        .post(url.clone())
        .header("Authorization", authorization(&url, key, &site()))
        .header("Content-Encoding", "aes128gcm")
        .header("TTL", (FRESH_MINUTES * 60).to_string())
        .header("Urgency", "high")
        .body(body)
        .send()
        .await
        // The address is a secret
        .map_err(|e| e.without_url().to_string())?;
    match answer.status() {
        s if s.is_success() => Ok(true),
        StatusCode::NOT_FOUND | StatusCode::GONE => Ok(false),
        s => Err(format!("The push service answered {s}")),
    }
}

/// Runs for as long as the server does.
pub async fn keep_sending(db: DatabaseConnection) {
    let client = Client::builder()
        .timeout(std::time::Duration::from_secs(20))
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .expect("A client without special needs");
    let mut interval = tokio::time::interval(LOOK);
    interval.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        interval.tick().await;
        if let Err(e) = send_new(&db, &client).await {
            error!("Unable to push notifications: {e:?}");
        }
    }
}

async fn send_new(db: &DatabaseConnection, client: &Client) -> Result<()> {
    let waiting = notification::Entity::find()
        .filter(notification::Column::Push.eq(true))
        .order_by_asc(notification::Column::Id)
        .all(db)
        .await
        .map_err(db_error)?;
    if waiting.is_empty() {
        return Ok(());
    }
    // Each is tried once: a late one is worse than none, and it is on the site too
    notification::Entity::update_many()
        .col_expr(notification::Column::Push, Expr::value(false))
        .filter(notification::Column::Id.is_in(waiting.iter().map(|n| n.id)))
        .exec(db)
        .await
        .map_err(db_error)?;
    let mut devices: HashMap<i32, Vec<push_subscription::Model>> = HashMap::new();
    for s in push_subscription::Entity::find()
        .filter(push_subscription::Column::UserId.is_in(waiting.iter().map(|n| n.user_id)))
        .all(db)
        .await
        .map_err(db_error)?
    {
        devices.entry(s.user_id).or_default().push(s);
    }
    if devices.is_empty() {
        return Ok(());
    }
    let key = key(db).await?;
    let since = Utc::now() - Duration::minutes(FRESH_MINUTES);
    let hidden = crate::pause::hidden_from(db, waiting.iter().map(|n| n.user_id).collect()).await?;
    let waiting = waiting
        .into_iter()
        .map(|n| crate::notify::without_result(n, &hidden));
    for n in waiting.filter(|n| n.created_at > since && !n.read) {
        let page = page_of(&n.key, n.user_id);
        // There is a limit of about 4000 bytes
        let body: String = n.body.chars().take(500).collect();
        let text = serde_json::json!({
            "title": n.title,
            "body": body,
            "page": format!("#/tournament/{}/{page}", n.fantasy_tournament_id),
            "tag": n.id.to_string(),
        })
        .to_string();
        for device in devices.get(&n.user_id).into_iter().flatten() {
            match send(client, &key, device, &text).await {
                Ok(true) => {}
                Ok(false) => unsubscribe(db, &device.endpoint).await?,
                Err(e) => warn!("Unable to push to device {}: {e}", device.id),
            }
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use p256::ecdsa::signature::Verifier;
    use p256::ecdsa::VerifyingKey;

    /// The example in RFC 8291.
    #[test]
    fn encrypts() {
        let device = device_key(
            "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
        )
        .unwrap();
        let ours = BASE64
            .decode("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw")
            .unwrap();
        let salt = BASE64.decode("DGv6ra1nlYgDCS1FRnbzlw").unwrap();
        let body = encrypt(
            b"When I grow up, I want to be a watermelon",
            &device,
            &secret("BTBZMqHH6r4Tts7J_aSIgg").unwrap(),
            &SecretKey::from_slice(&ours).unwrap(),
            salt.try_into().unwrap(),
        )
        .unwrap();
        assert_eq!(
            BASE64.encode(body),
            "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6Tlz\
             AC8wEqKK6PBru3jl7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN"
        );
    }

    #[test]
    fn signs() {
        let key = SecretKey::random(&mut OsRng);
        let url = Url::parse("https://fcm.googleapis.com/fcm/send/abc").unwrap();
        let header = authorization(&url, &key, "https://example.com");
        let token = header
            .strip_prefix("vapid t=")
            .unwrap()
            .split(',')
            .next()
            .unwrap();
        let (signed, signature) = token.rsplit_once('.').unwrap();
        let signature = Signature::from_slice(&BASE64.decode(signature).unwrap()).unwrap();
        let public = VerifyingKey::from(key.public_key());
        assert!(public.verify(signed.as_bytes(), &signature).is_ok());
        let claims = BASE64.decode(signed.split('.').nth(1).unwrap()).unwrap();
        let claims: serde_json::Value = serde_json::from_slice(&claims).unwrap();
        assert_eq!(claims["aud"], "https://fcm.googleapis.com");
    }

    #[test]
    fn only_push_services() {
        for good in [
            "https://fcm.googleapis.com/fcm/send/x",
            "https://updates.push.services.mozilla.com/wpush/v2/x",
            "https://web.push.apple.com/x",
        ] {
            assert!(is_known(good), "{good}");
        }
        for bad in [
            "http://fcm.googleapis.com/x",
            "https://localhost/x",
            "https://evilpush.apple.com/x",
            "https://push.apple.com.evil.example/x",
            "https://push.apple.com:8443/x",
            "https://user@push.apple.com/x",
            "nonsense",
        ] {
            assert!(!is_known(bad), "{bad}");
        }
    }
}
