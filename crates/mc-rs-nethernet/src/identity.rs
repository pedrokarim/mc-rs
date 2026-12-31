//! Assertions d'identité `a=identity` (guide Mojang § 5, go-nethernet `identity.go`).
//!
//! Dans la réponse, le serveur présente une clé P-384 durable : le client l'épingle à la première
//! connexion en HTTP clair (TOFU), et redemande confirmation au joueur si elle change. La clé est donc
//! enregistrée sur disque et relue à chaque démarrage.
//!
//! Format relevé sur BDS 1.26.66.1 (réponse capturée par le bot) et reproduit octet pour octet :
//! - enveloppe : base64 standard de
//!   `{"assertion":"{\"fingerprints\":\"…\",\"token\":\"…\"}","idp":{"domain":"self","protocol":"default"}}` ;
//! - jeton : en-tête `{"alg":"ES384","x5u":"<clé DER en base64>"}` puis `\n`, charge
//!   `{"cpk":{"crv":"P-384","kty":"EC","x":"…","y":"…"},"exp":<iat+60>,"iat":<iat>}` puis `\n`,
//!   signé ES384 par la clé du `cpk` ;
//! - empreintes : JWS détaché `{"alg":"ES384"}..<signature>` sur
//!   `{"fingerprint":[{"algorithm":"sha-256","digest":"…"}]}`.

use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD};
use base64::Engine;
use p384::ecdsa::signature::{Signer, Verifier};
use p384::ecdsa::{Signature, SigningKey, VerifyingKey};
use p384::elliptic_curve::sec1::ToEncodedPoint;
use p384::pkcs8::{DecodePrivateKey, EncodePublicKey};
use p384::{PublicKey, SecretKey};
use rand::rngs::OsRng;

/// Durée de validité du jeton du serveur : BDS écrit `exp = iat + 60`.
const TOKEN_LIFETIME_SECS: u64 = 60;

/// Clé d'opérateur du serveur et domaine annoncé dans `idp.domain`.
pub struct OperatorIdentity {
    key: SigningKey,
    /// Clé publique en DER, base64 standard (en-tête `x5u`, comme le jeton de BDS).
    x5u: String,
    /// Clé publique en JWK, déjà sérialisée dans l'ordre des clés de BDS.
    cpk_jwk: String,
    domain: String,
}

#[derive(Clone)]
pub struct SavedIdentity {
    path: std::path::PathBuf,
    active: std::sync::Arc<OperatorIdentity>,
}

impl std::fmt::Debug for SavedIdentity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SavedIdentity")
    }
}

impl SavedIdentity {
    pub(crate) fn new(path: std::path::PathBuf, active: std::sync::Arc<OperatorIdentity>) -> Self {
        Self { path, active }
    }

    pub fn exists(&self) -> std::io::Result<bool> {
        self.path.try_exists()
    }

    fn matches_active(&self) -> std::io::Result<()> {
        if !self.path.symlink_metadata()?.file_type().is_file() {
            return Err(std::io::Error::other("Not a regular key file"));
        }
        let pem = std::fs::read_to_string(&self.path)?;
        let key = OperatorIdentity::parse(&pem)?;
        if key.public_key() != self.active.key.verifying_key().into() {
            return Err(std::io::Error::other("Key file changed since startup"));
        }
        Ok(())
    }

    pub fn save(&self) -> std::io::Result<()> {
        if self.exists()? {
            return self.matches_active();
        }
        let key = SecretKey::from(&self.active.key);
        Self::write_new(&self.path, &key)
    }

    fn write_new(path: &Path, key: &SecretKey) -> std::io::Result<()> {
        use std::io::Write;
        let pem = key
            .to_sec1_pem(p384::pkcs8::LineEnding::LF)
            .map_err(|_| std::io::Error::other("Key encoding failed"))?;
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
            std::fs::create_dir_all(dir)?;
        }
        let mut options = std::fs::OpenOptions::new();
        options.create_new(true).write(true);
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            options.mode(0o600);
        }
        options.open(path)?.write_all(pem.as_bytes())
    }

    pub fn delete(&self) -> std::io::Result<()> {
        self.matches_active()?;
        std::fs::remove_file(&self.path)
    }
}

impl OperatorIdentity {
    fn parse(pem: &str) -> std::io::Result<SecretKey> {
        SecretKey::from_sec1_pem(pem)
            .or_else(|_| SecretKey::from_pkcs8_pem(pem))
            .map_err(|_| {
                std::io::Error::new(std::io::ErrorKind::InvalidData, "Invalid NetherNet key")
            })
    }

    /// Construit l'identité à partir d'une clé privée.
    pub fn new(secret: SecretKey, domain: &str) -> Self {
        let public = secret.public_key();
        let x5u = STANDARD.encode(
            public
                .to_public_key_der()
                .expect("une clé P-384 s'encode toujours en DER")
                .as_bytes(),
        );
        let point = public.to_encoded_point(false);
        let x = URL_SAFE_NO_PAD.encode(point.x().expect("point non compressé"));
        let y = URL_SAFE_NO_PAD.encode(point.y().expect("point non compressé"));
        let cpk_jwk = format!(r#"{{"crv":"P-384","kty":"EC","x":"{x}","y":"{y}"}}"#);
        Self {
            key: SigningKey::from(secret),
            x5u,
            cpk_jwk,
            domain: domain.to_string(),
        }
    }

    /// Lit la clé du fichier PEM, ou la crée et l'y enregistre : elle doit survivre aux redémarrages,
    /// sinon chaque joueur en HTTP clair revoit la demande de confiance (dragonfly `netherNetKey`).
    /// Accepte une clé SEC1 (`EC PRIVATE KEY`, ce qu'écrivent mc-rs et dragonfly) ou PKCS #8.
    pub fn load_or_create(path: &Path, domain: &str) -> std::io::Result<(Self, bool)> {
        match std::fs::read_to_string(path) {
            Ok(pem) => {
                let secret = Self::parse(&pem)?;
                Ok((Self::new(secret, domain), false))
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                let secret = SecretKey::random(&mut OsRng);
                SavedIdentity::write_new(path, &secret)?;
                Ok((Self::new(secret, domain), true))
            }
            Err(e) => Err(e),
        }
    }

    /// Empreinte SHA-256 de la clé publique (DER), à publier pour que les joueurs vérifient la clé
    /// que le client leur montre à la première connexion (guide Mojang § 5.2).
    pub fn public_key_sha256(&self) -> String {
        use sha2::{Digest, Sha256};
        let der = STANDARD.decode(&self.x5u).unwrap_or_default();
        Sha256::digest(der)
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect::<Vec<_>>()
            .join(":")
    }

    /// Valeur de `a=identity` pour une réponse dont les empreintes DTLS sont `fingerprints`.
    pub fn answer_attribute(&self, fingerprints: &[(String, String)]) -> String {
        self.answer_attribute_at(fingerprints, unix_now())
    }

    fn answer_attribute_at(&self, fingerprints: &[(String, String)], iat: u64) -> String {
        let header = format!(r#"{{"alg":"ES384","x5u":"{}"}}"#, self.x5u) + "\n";
        let claims = format!(
            r#"{{"cpk":{},"exp":{},"iat":{}}}"#,
            self.cpk_jwk,
            iat + TOKEN_LIFETIME_SECS,
            iat
        ) + "\n";
        let signing_input = format!(
            "{}.{}",
            URL_SAFE_NO_PAD.encode(header),
            URL_SAFE_NO_PAD.encode(claims)
        );
        let token = format!("{signing_input}.{}", self.sign(signing_input.as_bytes()));

        let jws_header = URL_SAFE_NO_PAD.encode(r#"{"alg":"ES384"}"#);
        let payload = URL_SAFE_NO_PAD.encode(canonical_fingerprints(fingerprints));
        let signature = self.sign(format!("{jws_header}.{payload}").as_bytes());
        let detached = format!("{jws_header}..{signature}");

        let assertion = format!(
            r#"{{"fingerprints":{},"token":{}}}"#,
            json_string(&detached),
            json_string(&token)
        );
        let envelope = format!(
            r#"{{"assertion":{},"idp":{{"domain":{},"protocol":"default"}}}}"#,
            json_string(&assertion),
            json_string(&self.domain)
        );
        STANDARD.encode(envelope)
    }

    fn sign(&self, data: &[u8]) -> String {
        let signature: Signature = self.key.sign(data);
        URL_SAFE_NO_PAD.encode(signature.to_bytes())
    }
}

/// Chaîne JSON échappée (guillemets compris).
fn json_string(s: &str) -> String {
    serde_json::to_string(s).expect("une chaîne se sérialise toujours")
}

/// JSON canonique des empreintes : clés triées, sans espace (guide Mojang § 5.1).
fn canonical_fingerprints(fingerprints: &[(String, String)]) -> String {
    let items: Vec<String> = fingerprints
        .iter()
        .map(|(algorithm, digest)| {
            format!(
                r#"{{"algorithm":{},"digest":{}}}"#,
                json_string(algorithm),
                json_string(digest)
            )
        })
        .collect();
    format!(r#"{{"fingerprint":[{}]}}"#, items.join(","))
}

/// Refus d'une offre dont l'assertion d'identité ne tient pas.
#[derive(Debug)]
pub struct IdentityError(pub String);

impl std::fmt::Display for IdentityError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

/// Vérifie l'assertion `a=identity` d'une offre (guide Mojang § 5.1, étapes 1, 2, 4 et 5) et rend
/// la clé `cpk` du joueur, en DER base64 comme l'`identityPublicKey` du paquet Login.
///
/// La signature du jeton par le service d'authentification (étape 3) n'est pas vérifiée, comme
/// chez BDS 1.26.66.1 et go-nethernet : BDS accepte, en `online-mode` vrai comme faux, une offre
/// dont la signature du jeton est altérée, et même un jeton expiré depuis une heure (mc-rs refuse
/// ce dernier, comme go-nethernet). Il refuse en revanche, code 37, des empreintes dont la
/// signature par le `cpk` ne tient pas. Le serveur exige ensuite que ce `cpk` soit la clé du Login,
/// dont la chaîne Xbox est vérifiée (contrôle `publicKeyConn` de gophertunnel) : un Login rejoué
/// sur une autre connexion WebRTC ne porte pas la clé qui a signé ses empreintes.
pub fn verify_offer(
    identity_b64: &str,
    fingerprints: &[(String, String)],
) -> Result<String, IdentityError> {
    verify_offer_at(identity_b64, fingerprints, unix_now())
}

fn verify_offer_at(
    identity_b64: &str,
    fingerprints: &[(String, String)],
    now: u64,
) -> Result<String, IdentityError> {
    let err = |m: &str| IdentityError(m.to_string());
    let envelope = STANDARD
        .decode(identity_b64.trim())
        .map_err(|_| err("a=identity n'est pas du base64"))?;
    let envelope: serde_json::Value =
        serde_json::from_slice(&envelope).map_err(|_| err("a=identity n'est pas du JSON"))?;
    if envelope["idp"]["protocol"].as_str() != Some("default") {
        return Err(err("idp.protocol différent de « default »"));
    }
    let assertion = envelope["assertion"]
        .as_str()
        .ok_or_else(|| err("assertion absente"))?;
    let assertion: serde_json::Value =
        serde_json::from_str(assertion).map_err(|_| err("assertion illisible"))?;
    let token = assertion["token"]
        .as_str()
        .ok_or_else(|| err("jeton absent"))?;
    let detached = assertion["fingerprints"]
        .as_str()
        .ok_or_else(|| err("empreintes signées absentes"))?;

    let claims = token
        .split('.')
        .nth(1)
        .and_then(|p| URL_SAFE_NO_PAD.decode(p).ok())
        .and_then(|p| serde_json::from_slice::<serde_json::Value>(&p).ok())
        .ok_or_else(|| err("charge du jeton illisible"))?;
    check_times(&claims, now)?;
    let public = claim_public_key(&claims["cpk"]).ok_or_else(|| err("cpk absent ou invalide"))?;

    let (header_b64, signature_b64) = detached
        .split_once("..")
        .ok_or_else(|| err("JWS des empreintes non détaché"))?;
    let header: serde_json::Value = URL_SAFE_NO_PAD
        .decode(header_b64)
        .ok()
        .and_then(|h| serde_json::from_slice(&h).ok())
        .ok_or_else(|| err("en-tête du JWS illisible"))?;
    if header["alg"].as_str() != Some("ES384") {
        return Err(err("algorithme du JWS différent de ES384"));
    }
    let signature = URL_SAFE_NO_PAD
        .decode(signature_b64)
        .ok()
        .and_then(|s| Signature::from_slice(&s).ok())
        .ok_or_else(|| err("signature du JWS illisible"))?;
    let signing_input = format!(
        "{header_b64}.{}",
        URL_SAFE_NO_PAD.encode(canonical_fingerprints(fingerprints))
    );
    VerifyingKey::from(&public)
        .verify(signing_input.as_bytes(), &signature)
        .map_err(|_| err("empreintes non signées par le cpk"))?;

    let der = public
        .to_public_key_der()
        .map_err(|_| err("cpk non encodable"))?;
    Ok(STANDARD.encode(der.as_bytes()))
}

/// Marge sur les dates du jeton, celle de go-jose (`jwt.DefaultLeeway`, une minute).
const CLOCK_LEEWAY_SECS: u64 = 60;

/// Dates du jeton, contrôlées comme go-nethernet (`claims.Validate`) : `exp` passé, `nbf` ou `iat`
/// à venir, à la marge près. Un claim absent n'est pas contrôlé.
fn check_times(claims: &serde_json::Value, now: u64) -> Result<(), IdentityError> {
    let at = |name: &str| claims[name].as_f64().map(|v| v.max(0.0) as u64);
    if at("exp").is_some_and(|exp| now > exp + CLOCK_LEEWAY_SECS) {
        return Err(IdentityError("jeton expiré".to_string()));
    }
    if at("nbf").is_some_and(|nbf| now + CLOCK_LEEWAY_SECS < nbf) {
        return Err(IdentityError("jeton pas encore valide".to_string()));
    }
    if at("iat").is_some_and(|iat| now + CLOCK_LEEWAY_SECS < iat) {
        return Err(IdentityError("jeton émis dans le futur".to_string()));
    }
    Ok(())
}

fn unix_now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Clé du claim `cpk` : DER en base64 (clients) ou JWK (serveurs depuis 26.40, go-nethernet
/// `parsePublicKey`).
fn claim_public_key(cpk: &serde_json::Value) -> Option<PublicKey> {
    match cpk {
        serde_json::Value::String(b64) => mc_rs_crypto::ecdh::parse_client_public_key(b64).ok(),
        serde_json::Value::Object(jwk) => {
            if jwk.get("kty")?.as_str()? != "EC" || jwk.get("crv")?.as_str()? != "P-384" {
                return None;
            }
            let x = URL_SAFE_NO_PAD.decode(jwk.get("x")?.as_str()?).ok()?;
            let y = URL_SAFE_NO_PAD.decode(jwk.get("y")?.as_str()?).ok()?;
            let mut sec1 = vec![4u8];
            sec1.extend_from_slice(&x);
            sec1.extend_from_slice(&y);
            PublicKey::from_sec1_bytes(&sec1).ok()
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fps() -> Vec<(String, String)> {
        vec![("sha-256".to_string(), "05:02:D0:0D".to_string())]
    }

    fn decode_envelope(attr: &str) -> serde_json::Value {
        serde_json::from_slice(&STANDARD.decode(attr).unwrap()).unwrap()
    }

    #[test]
    fn answer_has_bds_layout() {
        let id = OperatorIdentity::new(SecretKey::random(&mut OsRng), "self");
        let attr = id.answer_attribute_at(&fps(), 1_796_432_915);
        let raw = String::from_utf8(STANDARD.decode(&attr).unwrap()).unwrap();
        assert!(raw.starts_with(r#"{"assertion":"{\"fingerprints\":\"eyJhbGciOiJFUzM4NCJ9.."#));
        assert!(raw.ends_with(r#""idp":{"domain":"self","protocol":"default"}}"#));

        let envelope = decode_envelope(&attr);
        let assertion: serde_json::Value =
            serde_json::from_str(envelope["assertion"].as_str().unwrap()).unwrap();
        let token = assertion["token"].as_str().unwrap();
        let parts: Vec<&str> = token.split('.').collect();
        let header = String::from_utf8(URL_SAFE_NO_PAD.decode(parts[0]).unwrap()).unwrap();
        assert!(header.starts_with(r#"{"alg":"ES384","x5u":"MHYw"#));
        assert!(header.ends_with("\"}\n"));
        let claims = String::from_utf8(URL_SAFE_NO_PAD.decode(parts[1]).unwrap()).unwrap();
        assert!(claims.starts_with(r#"{"cpk":{"crv":"P-384","kty":"EC","x":""#));
        assert!(claims.ends_with("\"exp\":1796432975,\"iat\":1796432915}\n"));
    }

    #[test]
    fn answer_signatures_verify_with_cpk() {
        let id = OperatorIdentity::new(SecretKey::random(&mut OsRng), "self");
        let attr = id.answer_attribute(&fps());
        // Le JWK du jeton suffit à vérifier les empreintes, comme le fait le client.
        assert_eq!(verify_offer(&attr, &fps()).unwrap(), id.x5u);
        // Le jeton est auto-signé par la même clé.
        let envelope = decode_envelope(&attr);
        let assertion: serde_json::Value =
            serde_json::from_str(envelope["assertion"].as_str().unwrap()).unwrap();
        let token = assertion["token"].as_str().unwrap();
        let (input, sig) = token.rsplit_once('.').unwrap();
        let sig = Signature::from_slice(&URL_SAFE_NO_PAD.decode(sig).unwrap()).unwrap();
        assert!(id
            .key
            .verifying_key()
            .verify(input.as_bytes(), &sig)
            .is_ok());
    }

    #[test]
    fn offer_with_other_fingerprints_is_refused() {
        let id = OperatorIdentity::new(SecretKey::random(&mut OsRng), "self");
        let attr = id.answer_attribute(&fps());
        let other = vec![("sha-256".to_string(), "FF:FF".to_string())];
        assert!(verify_offer(&attr, &other).is_err());
    }

    #[test]
    fn expired_or_future_token_is_refused() {
        let id = OperatorIdentity::new(SecretKey::random(&mut OsRng), "self");
        let iat = 1_796_432_915;
        let attr = id.answer_attribute_at(&fps(), iat);
        // exp = iat + 60, plus une minute de marge.
        assert!(verify_offer_at(&attr, &fps(), iat + 120).is_ok());
        assert!(verify_offer_at(&attr, &fps(), iat + 121).is_err());
        assert!(verify_offer_at(&attr, &fps(), iat - 60).is_ok());
        assert!(verify_offer_at(&attr, &fps(), iat - 61).is_err());
    }

    #[test]
    fn managed_identity_does_not_replace_another_key() {
        let path = std::env::temp_dir().join(format!(
            "mc-rs-managed-{}-{}.pem",
            std::process::id(),
            unix_now()
        ));
        let (key, created) = OperatorIdentity::load_or_create(&path, "self").unwrap();
        assert!(created);
        let saved = SavedIdentity::new(path.clone(), std::sync::Arc::new(key));
        saved.delete().unwrap();
        assert!(!saved.exists().unwrap());
        saved.save().unwrap();
        saved.save().unwrap();
        saved.delete().unwrap();
        let (other, created) = OperatorIdentity::load_or_create(&path, "self").unwrap();
        assert!(created);
        assert!(saved.save().is_err());
        assert!(saved.delete().is_err());
        SavedIdentity::new(path, std::sync::Arc::new(other))
            .delete()
            .unwrap();
    }

    #[test]
    fn key_survives_restart() {
        let dir = std::env::temp_dir().join(format!("mcrs-nn-{}", rand::random::<u64>()));
        let path = dir.join("key.pem");
        let (a, created) = OperatorIdentity::load_or_create(&path, "self").unwrap();
        assert!(created);
        let (b, created) = OperatorIdentity::load_or_create(&path, "self").unwrap();
        assert!(!created);
        assert_eq!(a.x5u, b.x5u);
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
