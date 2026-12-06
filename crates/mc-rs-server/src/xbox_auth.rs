//! Authentification Xbox des joueurs (`[server] online_mode`), portée de PocketMine-MP
//! (`network/mcpe/auth/` : `AuthKeyProvider`, `FetchAuthKeysTask`, `ProcessOpenIdLoginTask`, `AuthJwtHelper`).
//!
//! Le client authentifié envoie dans son Login un jeton OpenID (`AuthenticationType` 0, champ `Token`), signé
//! en RS256 par le service d'autorisation de Minecraft. Ses clés publiques se lisent en HTTPS : découverte
//! des services (`client.discovery.minecraft-services.net`), configuration OpenID, puis jeu de clés (JWKS).
//! Le jeton doit porter l'émetteur annoncé par la configuration et l'audience du multijoueur ; sa clé `cpk`
//! signe ensuite les données client du Login.
//!
//! Comme PocketMine-MP, les clés sont relues quand un jeton porte un identifiant de clé inconnu, au plus
//! une fois par demi-heure. mc-rs les lit dès le démarrage, dans un thread, pour qu'elles soient là au
//! premier Login ; tant qu'elles manquent, un joueur est refusé.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};

use jsonwebtoken::{Algorithm, DecodingKey, Validation};
use serde::Deserialize;
use tracing::{info, warn};

/// Audience du jeton OpenID (`ProcessOpenIdLoginTask::MOJANG_AUDIENCE`).
const MOJANG_AUDIENCE: &str = "api://auth-minecraft-services/multiplayer";
const AUTH_SERVICE_FALLBACK: &str = "https://authorization.franchise.minecraft-services.net";
const OPENID_CONFIGURATION_PATH: &str = "/.well-known/openid-configuration";
const KEYS_PATH: &str = "/.well-known/keys";
/// `AuthKeyProvider::ALLOWED_REFRESH_INTERVAL`.
const REFRESH_INTERVAL: Duration = Duration::from_secs(30 * 60);
/// `AuthJwtHelper::CLOCK_DRIFT_MAX`.
const CLOCK_DRIFT_MAX: u64 = 60;
const HTTP_TIMEOUT: Duration = Duration::from_secs(10);

/// Clés de signature du service d'autorisation, par identifiant (`AuthKeyring`).
struct Keyring {
    issuer: String,
    keys: HashMap<String, DecodingKey>,
}

/// Identité tirée d'un jeton vérifié.
pub struct VerifiedIdentity {
    pub xuid: String,
    pub display_name: String,
    /// Clé publique du client (DER en base64), pour l'échange de clés du chiffrement.
    pub public_key_b64: String,
}

pub struct XboxAuth {
    keyring: RwLock<Option<Keyring>>,
    last_fetch: Mutex<Option<Instant>>,
    fetching: AtomicBool,
}

impl std::fmt::Debug for XboxAuth {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let keys = self
            .keyring
            .read()
            .ok()
            .and_then(|k| k.as_ref().map(|k| k.keys.len()))
            .unwrap_or(0);
        f.debug_struct("XboxAuth").field("keys", &keys).finish()
    }
}

/// Corps du jeton OpenID (`XboxAuthJwtBody` : tous ses champs sont exigés). Le JsonMapper de PocketMine-MP
/// convertit un nombre en chaîne, et les jetons réels portent `pfcd` en nombre (date en secondes) : chaque
/// champ accepte une chaîne ou un nombre.
#[derive(Deserialize)]
#[allow(dead_code)]
struct XboxAuthClaims {
    #[serde(deserialize_with = "scalar_string")]
    ipt: String,
    #[serde(deserialize_with = "scalar_string")]
    pfcd: String,
    #[serde(deserialize_with = "scalar_string")]
    tid: String,
    #[serde(deserialize_with = "scalar_string")]
    mid: String,
    #[serde(deserialize_with = "scalar_string")]
    xid: String,
    #[serde(deserialize_with = "scalar_string")]
    xname: String,
    #[serde(deserialize_with = "scalar_string")]
    cpk: String,
}

fn scalar_string<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<String, D::Error> {
    match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::String(s) => Ok(s),
        serde_json::Value::Number(n) => Ok(n.to_string()),
        other => Err(serde::de::Error::custom(format!(
            "expected a string, got {other}"
        ))),
    }
}

impl XboxAuth {
    /// Service prêt, clés demandées tout de suite dans un thread.
    pub fn start() -> Arc<Self> {
        let auth = Arc::new(Self {
            keyring: RwLock::new(None),
            last_fetch: Mutex::new(None),
            fetching: AtomicBool::new(false),
        });
        auth.refresh_in_background();
        auth
    }

    /// Relit les clés dans un thread, sauf si une lecture est déjà en cours (`AuthKeyProvider::fetchKeys`).
    fn refresh_in_background(self: &Arc<Self>) {
        if self.fetching.swap(true, Ordering::AcqRel) {
            return;
        }
        let auth = Arc::clone(self);
        std::thread::spawn(move || {
            info!("Fetching new authentication keys");
            match fetch_keyring() {
                Ok(keyring) => {
                    let mut ids: Vec<&String> = keyring.keys.keys().collect();
                    ids.sort();
                    info!(
                        "Fetched {} authentication keys from issuer {}, key IDs: {}",
                        keyring.keys.len(),
                        keyring.issuer,
                        ids.iter().map(|s| s.as_str()).collect::<Vec<_>>().join(", ")
                    );
                    if let Ok(mut slot) = auth.keyring.write() {
                        *slot = Some(keyring);
                    }
                }
                Err(error) => warn!(
                    "Failed to fetch authentication keys from Mojang's API, Xbox players cannot join: {error}"
                ),
            }
            if let Ok(mut last) = auth.last_fetch.lock() {
                *last = Some(Instant::now());
            }
            auth.fetching.store(false, Ordering::Release);
        });
    }

    /// Vérifie le jeton OpenID du Login et les données client qu'il couvre (`ProcessOpenIdLoginTask`).
    pub fn verify(
        self: &Arc<Self>,
        token: &str,
        client_data_jwt: &str,
    ) -> Result<VerifiedIdentity, String> {
        let header =
            jsonwebtoken::decode_header(token).map_err(|e| format!("invalid token header: {e}"))?;
        let key_id = header.kid.ok_or("token without key ID")?;
        let (issuer, key) = {
            let keyring = self.keyring.read().map_err(|_| "keyring lock poisoned")?;
            match keyring.as_ref() {
                Some(k) => (k.issuer.clone(), k.keys.get(&key_id).cloned()),
                None => (String::new(), None),
            }
        };
        let Some(key) = key else {
            // Clé inconnue : relecture des clés si la dernière date (`AuthKeyProvider::getKey`).
            let stale = self
                .last_fetch
                .lock()
                .map(|last| last.is_none_or(|t| t.elapsed() >= REFRESH_INTERVAL))
                .unwrap_or(true);
            if stale {
                self.refresh_in_background();
            }
            return Err(format!("Unrecognized authentication key ID: {key_id}"));
        };

        let mut validation = Validation::new(Algorithm::RS256);
        validation.set_audience(&[MOJANG_AUDIENCE]);
        validation.set_issuer(&[issuer]);
        validation.set_required_spec_claims(&["aud", "iss"]);
        validation.validate_nbf = true;
        validation.leeway = CLOCK_DRIFT_MAX;
        let claims = jsonwebtoken::decode::<XboxAuthClaims>(token, &key, &validation)
            .map_err(|e| format!("invalid token: {e}"))?
            .claims;

        mc_rs_crypto::jwt::verify_self_signed(client_data_jwt, &claims.cpk)
            .map_err(|e| format!("invalid client data: {e}"))?;
        Ok(VerifiedIdentity {
            xuid: claims.xid,
            display_name: claims.xname,
            public_key_b64: claims.cpk,
        })
    }
}

/// `FetchAuthKeysTask::onRun` : une étape qui échoue passe à la valeur de repli, comme PocketMine-MP.
fn fetch_keyring() -> Result<Keyring, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(HTTP_TIMEOUT))
        .build()
        .into();
    let mut errors = Vec::new();
    let service = auth_service_uri(&agent).unwrap_or_else(|e| {
        errors.push(e);
        AUTH_SERVICE_FALLBACK.to_string()
    });
    let (jwks_uri, issuer) = match openid_configuration(&agent, &service) {
        Ok(config) => (config.jwks_uri, config.issuer),
        Err(e) => {
            errors.push(e);
            (format!("{service}{KEYS_PATH}"), service.clone())
        }
    };
    if !errors.is_empty() {
        warn!(
            "Errors while fetching authentication keys:\n\t- {}",
            errors.join("\n\t- ")
        );
    }
    let keys = signing_keys(&agent, &jwks_uri)?;
    if keys.is_empty() {
        return Err("no valid authentication keys returned".into());
    }
    Ok(Keyring { issuer, keys })
}

fn get_json(agent: &ureq::Agent, url: &str) -> Result<serde_json::Value, String> {
    let body = agent
        .get(url)
        .call()
        .map_err(|e| format!("Failed accessing \"{url}\": {e}"))?
        .body_mut()
        .read_to_string()
        .map_err(|e| format!("Failed reading \"{url}\": {e}"))?;
    serde_json::from_str(&body).map_err(|e| format!("Invalid JSON from \"{url}\": {e}"))
}

/// Adresse du service d'autorisation, d'après la découverte des services de cette version du jeu.
fn auth_service_uri(agent: &ureq::Agent) -> Result<String, String> {
    let url = format!(
        "https://client.discovery.minecraft-services.net/api/v1.0/discovery/MinecraftPE/builds/{}",
        mc_rs_proto::MINECRAFT_VERSION
    );
    let json = get_json(agent, &url)?;
    json["result"]["serviceEnvironments"]["auth"]["prod"]["serviceUri"]
        .as_str()
        .map(str::to_string)
        .ok_or_else(|| format!("Invalid discovery document from \"{url}\""))
}

struct OpenIdConfiguration {
    issuer: String,
    jwks_uri: String,
}

fn openid_configuration(agent: &ureq::Agent, service: &str) -> Result<OpenIdConfiguration, String> {
    let url = format!("{service}{OPENID_CONFIGURATION_PATH}");
    let json = get_json(agent, &url)?;
    match (json["issuer"].as_str(), json["jwks_uri"].as_str()) {
        (Some(issuer), Some(jwks_uri)) => Ok(OpenIdConfiguration {
            issuer: issuer.to_string(),
            jwks_uri: jwks_uri.to_string(),
        }),
        _ => Err(format!("Invalid OpenID configuration from \"{url}\"")),
    }
}

/// Clés RSA de signature (`use` = `sig`, `kty` = `RSA`), les autres écartées (`AuthKeyProvider::onKeysFetched`).
fn signing_keys(agent: &ureq::Agent, url: &str) -> Result<HashMap<String, DecodingKey>, String> {
    let json = get_json(agent, url)?;
    let entries = json["keys"]
        .as_array()
        .ok_or_else(|| format!("Invalid key set from \"{url}\""))?;
    let mut keys = HashMap::new();
    for entry in entries {
        let (Some(kid), Some(n), Some(e)) = (
            entry["kid"].as_str(),
            entry["n"].as_str(),
            entry["e"].as_str(),
        ) else {
            return Err(format!("Invalid key in the key set from \"{url}\""));
        };
        if entry["use"].as_str() != Some("sig") || entry["kty"].as_str() != Some("RSA") {
            warn!("Key ID {kid} is not an RSA signing key, ignored");
            continue;
        }
        match DecodingKey::from_rsa_components(n, e) {
            Ok(key) => {
                keys.insert(kid.to_string(), key);
            }
            Err(error) => warn!("Failed to parse RSA public key for key ID {kid}: {error}"),
        }
    }
    Ok(keys)
}
