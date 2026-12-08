use serde::Serialize;
use std::net::SocketAddr;

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionProvider {
    pub id: String,
    pub display_name: String,
    pub status: String,
    pub detected: bool,
    pub secure: bool,
    pub mutating_actions: bool,
    pub limitation: String,
}

#[derive(Clone, Debug, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConnectionSnapshot {
    pub bind: String,
    pub loopback: bool,
    pub secure_origin: bool,
    pub providers: Vec<ConnectionProvider>,
    pub policy: Vec<String>,
}

pub fn snapshot(bind: SocketAddr, tls_enabled: bool, secure_cookies: bool) -> ConnectionSnapshot {
    let loopback = bind.ip().is_loopback();
    let secure_origin = tls_enabled || secure_cookies;
    let mut providers = vec![ConnectionProvider {
        id: "loopback".to_owned(),
        display_name: "Loopback".to_owned(),
        status: if loopback { "ready" } else { "not-selected" }.to_owned(),
        detected: loopback,
        secure: true,
        mutating_actions: false,
        limitation: "The default local path never exposes a public endpoint.".to_owned(),
    }];
    providers.push(ConnectionProvider {
        id: "built-in-https".to_owned(),
        display_name: "Built-in HTTPS".to_owned(),
        status: if tls_enabled {
            "ready"
        } else {
            "not-configured"
        }
        .to_owned(),
        detected: tls_enabled,
        secure: tls_enabled,
        mutating_actions: false,
        limitation: "Certificate and key ownership remain with the operator.".to_owned(),
    });
    for (id, display_name, limitation) in [
        (
            "existing-vpn",
            "Existing VPN",
            "VPN routing is operator-managed and cannot be inferred from a browser.",
        ),
        (
            "reverse-proxy",
            "Trusted reverse proxy",
            "Reverse proxy lifecycle is not changed by CodexPilot.",
        ),
        (
            "tailscale",
            "Tailscale Serve/Funnel",
            "No automatic installation, login or public exposure is performed.",
        ),
        (
            "cloudflare-named-tunnel",
            "Cloudflare named tunnel",
            "No third-party login or tunnel token is accepted by the service.",
        ),
        (
            "quick-tunnel",
            "Experimental Quick Tunnel",
            "Public exposure requires a separate explicit security review.",
        ),
        (
            "ddns",
            "Dynamic DNS",
            "DNS registration and credentials remain operator-managed.",
        ),
    ] {
        providers.push(ConnectionProvider {
            id: id.to_owned(),
            display_name: display_name.to_owned(),
            status: "operator-managed".to_owned(),
            detected: false,
            secure: false,
            mutating_actions: false,
            limitation: limitation.to_owned(),
        });
    }
    ConnectionSnapshot {
        bind: bind.to_string(),
        loopback,
        secure_origin,
        providers,
        policy: vec![
            "public exposure requires explicit operator consent".to_owned(),
            "pairing is single-use, expiring and revocable".to_owned(),
            "provider credentials are never logged or copied between hosts".to_owned(),
            "connection mutations are not retried after uncertain outcomes".to_owned(),
        ],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn loopback_is_the_safe_default() {
        let value = snapshot("127.0.0.1:8787".parse().unwrap(), false, false);
        assert!(value.loopback);
        assert!(!value.secure_origin);
        assert_eq!(value.providers[0].status, "ready");
        assert!(value
            .providers
            .iter()
            .all(|provider| !provider.mutating_actions));
    }

    #[test]
    fn tls_is_reported_without_claiming_provider_login() {
        let value = snapshot("10.0.0.4:8443".parse().unwrap(), true, false);
        assert!(!value.loopback);
        assert!(value.secure_origin);
        assert_eq!(value.providers[1].status, "ready");
        assert_eq!(value.providers[2].status, "operator-managed");
    }
}
