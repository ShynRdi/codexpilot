//! Standards-based Web Push delivery.
//!
//! This module deliberately keeps the private VAPID key separate from the
//! authentication configuration. The Web Push crate owns VAPID signing and
//! RFC 8291 encryption; this module owns endpoint policy, bounded transport,
//! delivery state, and event deduplication.

use anyhow::{bail, Context, Result};
use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
use reqwest::{redirect::Policy, Client};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs,
    net::{IpAddr, SocketAddr},
    path::Path,
    sync::{Arc, Mutex},
    time::Duration,
};
use tokio::{net::lookup_host, sync::Semaphore, time::timeout};
use url::Url;
use web_push::{
    request_builder::build_request, ContentEncoding, SubscriptionInfo, Urgency,
    VapidSignatureBuilder, WebPushMessageBuilder,
};

const VAPID_KEY_FILE: &str = "vapid.json";
const PUSH_TIMEOUT: Duration = Duration::from_secs(8);
const PUSH_TTL: u32 = 300;
const MAX_PAYLOAD: usize = 3800;

#[derive(Clone, Debug, Serialize, Deserialize)]
struct VapidFile {
    private_key: String,
}

#[derive(Clone, Debug)]
pub struct VapidState {
    private_key: String,
    public_key: String,
    pub subject: Option<String>,
}

impl VapidState {
    pub fn load_or_create(config_path: &Path) -> Result<Self> {
        let path = config_path.with_file_name(VAPID_KEY_FILE);
        let private_key = if path.exists() {
            let bytes = fs::read(&path).with_context(|| format!("read {}", path.display()))?;
            #[cfg(unix)]
            if let Ok(metadata) = fs::metadata(&path) {
                if metadata.permissions().mode() & 0o077 != 0 {
                    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
                }
            }
            let file: VapidFile = serde_json::from_slice(&bytes).context("parse VAPID key file")?;
            validate_private_key(&file.private_key)?;
            file.private_key
        } else {
            let private_key = generate_private_key();
            let file = serde_json::to_vec(&VapidFile {
                private_key: private_key.clone(),
            })?;
            write_restricted(&path, &file)?;
            private_key
        };

        let public_key = public_key_for(&private_key)?;
        let subject = std::env::var("CODEXPILOT_VAPID_SUBJECT")
            .ok()
            .and_then(|value| validate_subject(&value).ok());
        Ok(Self {
            private_key,
            public_key,
            subject,
        })
    }

    pub fn public_key(&self) -> &str {
        &self.public_key
    }

    pub fn configured(&self) -> bool {
        self.subject.is_some()
    }

    pub fn subject_configured(&self) -> bool {
        self.subject.is_some()
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushKeys {
    pub p256dh: String,
    pub auth: String,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PushSubscriptionData {
    pub endpoint: String,
    pub keys: PushKeys,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct DeliveryOutcome {
    pub status: String,
    pub http_status: Option<u16>,
    pub detail: Option<String>,
}

pub fn topic_for(event_id: &str) -> String {
    let digest = Sha256::digest(event_id.as_bytes());
    URL_SAFE_NO_PAD.encode(&digest[..18])
}

#[derive(Clone)]
pub struct PushSender {
    vapid: VapidState,
    slots: Arc<Semaphore>,
    inflight: Arc<Mutex<HashSet<String>>>,
}

impl PushSender {
    pub fn new(vapid: VapidState) -> Result<Self> {
        Ok(Self {
            vapid,
            slots: Arc::new(Semaphore::new(4)),
            inflight: Arc::new(Mutex::new(HashSet::new())),
        })
    }

    pub fn vapid(&self) -> &VapidState {
        &self.vapid
    }

    pub fn claim_event(&self, event_id: &str) -> bool {
        let Ok(mut inflight) = self.inflight.lock() else {
            return false;
        };
        if inflight.len() >= 512 {
            inflight.clear();
        }
        inflight.insert(event_id.to_owned())
    }

    pub async fn send(
        &self,
        subscription: &PushSubscriptionData,
        payload: &[u8],
        topic: &str,
    ) -> DeliveryOutcome {
        if payload.is_empty() || payload.len() > MAX_PAYLOAD {
            return DeliveryOutcome {
                status: "rejected".to_owned(),
                http_status: None,
                detail: Some("payload exceeds the Web Push limit".to_owned()),
            };
        }
        let Some(subject) = self.vapid.subject.as_deref() else {
            return DeliveryOutcome {
                status: "unavailable".to_owned(),
                http_status: None,
                detail: Some("CODEXPILOT_VAPID_SUBJECT is not configured".to_owned()),
            };
        };
        let (host, address) = match validated_endpoint(&subscription.endpoint).await {
            Ok(address) => address,
            Err(error) => {
                return DeliveryOutcome {
                    status: "rejected".to_owned(),
                    http_status: None,
                    detail: Some(error),
                }
            }
        };
        let info = SubscriptionInfo::new(
            subscription.endpoint.clone(),
            subscription.keys.p256dh.clone(),
            subscription.keys.auth.clone(),
        );
        let mut signature = match VapidSignatureBuilder::from_base64_no_sub(&self.vapid.private_key)
        {
            Ok(builder) => builder.add_sub_info(&info),
            Err(error) => return rejected(format!("invalid VAPID key: {error}")),
        };
        signature.add_claim("sub", subject);
        let signature = match signature.build() {
            Ok(signature) => signature,
            Err(error) => return rejected(format!("VAPID signing failed: {error}")),
        };
        let mut message = WebPushMessageBuilder::new(&info);
        message.set_payload(ContentEncoding::Aes128Gcm, payload);
        message.set_ttl(PUSH_TTL);
        message.set_urgency(Urgency::Normal);
        message.set_topic(topic.to_owned());
        message.set_vapid_signature(signature);
        let message = match message.build() {
            Ok(message) => message,
            Err(error) => return rejected(format!("payload encryption failed: {error}")),
        };
        let request = build_request::<Vec<u8>>(message);
        let uri = request.uri().to_string();
        let client = match Client::builder()
            .https_only(true)
            .redirect(Policy::none())
            .connect_timeout(PUSH_TIMEOUT)
            .timeout(PUSH_TIMEOUT)
            .resolve(&host, address)
            .build()
        {
            Ok(client) => client,
            Err(_) => return unavailable("push service client could not be created".to_owned()),
        };
        let mut builder = client.post(uri).body(request.body().clone());
        for (name, value) in request.headers() {
            let Ok(value) = value.to_str() else {
                return rejected("invalid generated Web Push header".to_owned());
            };
            builder = builder.header(name.as_str(), value);
        }
        let _permit = match self.slots.acquire().await {
            Ok(permit) => permit,
            Err(_) => return unavailable("Web Push sender is shutting down".to_owned()),
        };
        let response = match timeout(PUSH_TIMEOUT, builder.send()).await {
            Ok(Ok(response)) => response,
            Ok(Err(error)) => return unavailable(sanitize_transport_error(&error)),
            Err(_) => return unavailable("push service request timed out".to_owned()),
        };
        let status = response.status();
        if status.is_success() {
            DeliveryOutcome {
                status: "submitted".to_owned(),
                http_status: Some(status.as_u16()),
                detail: None,
            }
        } else if status.as_u16() == 404 || status.as_u16() == 410 {
            DeliveryOutcome {
                status: "expired".to_owned(),
                http_status: Some(status.as_u16()),
                detail: Some("push service rejected the subscription".to_owned()),
            }
        } else if status.as_u16() == 429 || status.is_server_error() {
            DeliveryOutcome {
                status: "unavailable".to_owned(),
                http_status: Some(status.as_u16()),
                detail: Some("push service returned a temporary error".to_owned()),
            }
        } else {
            DeliveryOutcome {
                status: "rejected".to_owned(),
                http_status: Some(status.as_u16()),
                detail: Some("push service rejected the request".to_owned()),
            }
        }
    }
}

fn rejected(detail: String) -> DeliveryOutcome {
    DeliveryOutcome {
        status: "rejected".to_owned(),
        http_status: None,
        detail: Some(detail),
    }
}

fn unavailable(detail: String) -> DeliveryOutcome {
    DeliveryOutcome {
        status: "unavailable".to_owned(),
        http_status: None,
        detail: Some(detail),
    }
}

fn sanitize_transport_error(error: &reqwest::Error) -> String {
    if error.is_timeout() {
        "push service request timed out".to_owned()
    } else if error.is_connect() {
        "push service could not be reached".to_owned()
    } else {
        "push service request failed".to_owned()
    }
}

fn validate_private_key(value: &str) -> Result<()> {
    let bytes = URL_SAFE_NO_PAD
        .decode(value)
        .context("decode VAPID private key")?;
    if bytes.len() != 32 {
        bail!("VAPID private key must be 32 bytes");
    }
    VapidSignatureBuilder::from_base64_no_sub(value)
        .map_err(|error| anyhow::anyhow!("validate VAPID private key: {error}"))?;
    Ok(())
}

fn generate_private_key() -> String {
    loop {
        let mut bytes = [0u8; 32];
        getrandom::fill(&mut bytes).expect("OS randomness is required for VAPID keys");
        let candidate = URL_SAFE_NO_PAD.encode(bytes);
        if validate_private_key(&candidate).is_ok() {
            return candidate;
        }
    }
}

fn public_key_for(private_key: &str) -> Result<String> {
    let builder = VapidSignatureBuilder::from_base64_no_sub(private_key)
        .map_err(|error| anyhow::anyhow!("derive VAPID public key: {error}"))?;
    Ok(URL_SAFE_NO_PAD.encode(builder.get_public_key()))
}

fn validate_subject(value: &str) -> Result<String> {
    let value = value.trim();
    if let Some(mailto) = value.strip_prefix("mailto:") {
        if value.len() > 256 || !mailto.contains('@') {
            bail!("VAPID mailto subject is invalid");
        }
        return Ok(value.to_owned());
    }
    let url = Url::parse(value).context("VAPID subject must be mailto: or HTTPS")?;
    if url.scheme() != "https" || url.host_str().is_none() || url.username() != "" {
        bail!("VAPID subject must be mailto: or HTTPS without credentials");
    }
    Ok(value.to_owned())
}

async fn validated_endpoint(endpoint: &str) -> Result<(String, SocketAddr), String> {
    let url = Url::parse(endpoint).map_err(|_| "push endpoint is malformed".to_owned())?;
    if url.scheme() != "https"
        || url.username() != ""
        || url.password().is_some()
        || url.fragment().is_some()
        || url.port().is_some_and(|port| port != 443)
    {
        return Err("push endpoint must be HTTPS without credentials or unusual ports".to_owned());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "push endpoint has no host".to_owned())?
        .to_ascii_lowercase();
    let allowed = [
        "web.push.apple.com",
        "updates.push.services.mozilla.com",
        "fcm.googleapis.com",
    ];
    if !allowed
        .iter()
        .any(|root| host == *root || host.ends_with(&format!(".{root}")))
    {
        return Err("push endpoint host is not an authorized browser push service".to_owned());
    }
    let addresses = lookup_host((host.as_str(), 443))
        .await
        .map_err(|_| "push service DNS lookup failed".to_owned())?;
    let addresses = addresses.collect::<Vec<_>>();
    if addresses.is_empty()
        || addresses
            .iter()
            .any(|address| unsafe_destination(address.ip()))
    {
        return Err("push service DNS resolved to a private or local address".to_owned());
    }
    Ok((host, addresses[0]))
}

fn unsafe_destination(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(ip) => {
            let octets = ip.octets();
            ip.is_private()
                || ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || octets[0] == 0
                || (octets[0] == 100 && (64..=127).contains(&octets[1]))
                || (octets[0] == 169 && octets[1] == 254)
                || (octets[0] == 192 && octets[1] == 0 && octets[2] == 0)
                || (octets[0] == 192 && octets[1] == 0 && octets[2] == 2)
                || (octets[0] == 198 && octets[1] == 18)
                || (octets[0] == 198 && octets[1] == 51 && octets[2] == 100)
                || (octets[0] == 203 && octets[1] == 0 && octets[2] == 113)
        }
        IpAddr::V6(ip) => {
            ip.is_loopback()
                || ip.is_unspecified()
                || ip.is_multicast()
                || ip.is_unique_local()
                || ip.is_unicast_link_local()
        }
    }
}

fn write_restricted(path: &Path, bytes: &[u8]) -> Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
        #[cfg(unix)]
        fs::set_permissions(parent, fs::Permissions::from_mode(0o700))?;
    }
    let temporary = path.with_extension("tmp");
    fs::write(&temporary, bytes)?;
    #[cfg(unix)]
    fs::set_permissions(&temporary, fs::Permissions::from_mode(0o600))?;
    fs::rename(temporary, path)?;
    Ok(())
}

#[cfg(unix)]
use std::os::unix::fs::PermissionsExt;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vapid_key_persists_and_public_key_is_derived() {
        let directory =
            std::env::temp_dir().join(format!("codexpilot-push-test-{}", random_suffix()));
        fs::create_dir_all(&directory).unwrap();
        let config = directory.join("config.json");
        let first = VapidState::load_or_create(&config).unwrap();
        let second = VapidState::load_or_create(&config).unwrap();
        assert_eq!(first.public_key(), second.public_key());
        assert!(!first.public_key().is_empty());
        let contents = fs::read(directory.join(VAPID_KEY_FILE)).unwrap();
        assert!(!String::from_utf8_lossy(&contents).contains(first.public_key()));
        let _ = fs::remove_dir_all(directory);
    }

    fn random_suffix() -> String {
        generate_private_key()
    }

    #[test]
    fn subject_requires_explicit_valid_configuration() {
        assert!(validate_subject("mailto:owner@example.invalid").is_ok());
        assert!(validate_subject("https://example.invalid/contact").is_ok());
        assert!(validate_subject("mailto:not-an-email").is_err());
        assert!(validate_subject("http://example.invalid").is_err());
    }

    #[tokio::test]
    async fn endpoint_policy_rejects_private_and_unknown_destinations() {
        assert!(validated_endpoint("http://127.0.0.1:8080/push")
            .await
            .is_err());
        assert!(validated_endpoint("https://example.invalid/push")
            .await
            .is_err());
        assert!(validated_endpoint("https://web.push.apple.com:8443/push")
            .await
            .is_err());
    }

    #[test]
    fn encrypted_request_contains_vapid_and_content_encoding() {
        let private_key = generate_private_key();
        let info = SubscriptionInfo::new(
            "https://updates.push.services.mozilla.com/wpush/v2/example",
            "BH1HTeKM7-NwaLGHEqxeu2IamQaVVLkcsFHPIHmsCnqxcBHPQBprF41bEMOr3O1hUQ2jU1opNEm1F_lZV_sxMP8",
            "sBXU5_tIYz-5w7G2B25BEw",
        );
        let mut signature = VapidSignatureBuilder::from_base64_no_sub(&private_key)
            .unwrap()
            .add_sub_info(&info);
        signature.add_claim("sub", "mailto:owner@example.invalid");
        let mut builder = WebPushMessageBuilder::new(&info);
        builder.set_payload(ContentEncoding::Aes128Gcm, b"generic test");
        builder.set_vapid_signature(signature.build().unwrap());
        let request = build_request::<Vec<u8>>(builder.build().unwrap());
        assert_eq!(request.headers()["Content-Encoding"], "aes128gcm");
        assert!(request.headers().get("Authorization").is_some());
        assert!(!request.body().is_empty());
    }
}
