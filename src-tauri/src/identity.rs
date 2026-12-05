//! Identidade local: Nick#0000 + par de chaves Ed25519.
//!
//! Todo o registro (incluindo a chave privada) é gravado como um único segredo
//! no cofre nativo do SO (Windows Credential Manager, macOS Keychain ou Secret
//! Service), que o protege com criptografia vinculada ao usuário do SO.
//! A chave privada nunca é enviada ao frontend.
//!
//! A identidade só é recriada se o item do cofre deixar de existir.
//! `create` recusa sobrescrever uma identidade existente.

use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use ed25519_dalek::SigningKey;
use rand::{rngs::OsRng, Rng};
use serde::{Deserialize, Serialize};
use tauri::State;

const VAULT_SERVICE: &str = "org.playtogetheranywhere.app";
const VAULT_ACCOUNT: &str = "local-identity";
const RECORD_VERSION: u32 = 1;

pub const NICK_MIN: usize = 3;
pub const NICK_MAX: usize = 20;

#[derive(Debug, thiserror::Error)]
pub enum IdentityError {
    #[error("Nick inválido: use de 3 a 20 caracteres entre letras, números, \"_\" ou \"-\".")]
    InvalidNick,
    #[error("Já existe uma identidade neste computador.")]
    AlreadyExists,
    #[error("Não foi possível acessar o cofre do sistema: {0}")]
    Vault(String),
    #[error("A identidade guardada no cofre está corrompida ou tem formato desconhecido.")]
    Corrupted,
}

/// Armazenamento de segredos. Abstraído para permitir testes sem o cofre real.
pub trait Vault: Send + Sync {
    fn load(&self) -> Result<Option<String>, IdentityError>;
    fn save(&self, secret: &str) -> Result<(), IdentityError>;
}

/// Cofre nativo do sistema operacional.
pub struct OsVault;

impl OsVault {
    fn entry() -> Result<keyring::Entry, IdentityError> {
        keyring::Entry::new(VAULT_SERVICE, VAULT_ACCOUNT).map_err(|e| IdentityError::Vault(e.to_string()))
    }
}

impl Vault for OsVault {
    fn load(&self) -> Result<Option<String>, IdentityError> {
        match Self::entry()?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(IdentityError::Vault(e.to_string())),
        }
    }

    fn save(&self, secret: &str) -> Result<(), IdentityError> {
        Self::entry()?
            .set_password(secret)
            .map_err(|e| IdentityError::Vault(e.to_string()))
    }
}

/// Registro completo guardado no cofre.
#[derive(Serialize, Deserialize)]
struct StoredIdentity {
    version: u32,
    nick: String,
    tag: u16,
    /// Hex de 32 bytes.
    public_key: String,
    /// Hex de 32 bytes (semente Ed25519). Nunca sai do backend.
    secret_key: String,
    created_at: u64,
}

/// Parte da identidade que pode ser mostrada ao frontend.
#[derive(Debug, Serialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PublicIdentity {
    pub nick: String,
    pub tag: String,
    pub display_name: String,
    pub public_key: String,
    pub created_at: u64,
}

impl From<&StoredIdentity> for PublicIdentity {
    fn from(s: &StoredIdentity) -> Self {
        let tag = format!("{:04}", s.tag);
        PublicIdentity {
            display_name: format!("{}#{}", s.nick, tag),
            nick: s.nick.clone(),
            tag,
            public_key: s.public_key.clone(),
            created_at: s.created_at,
        }
    }
}

pub fn validate_nick(raw: &str) -> Result<String, IdentityError> {
    let nick = raw.trim();
    let len = nick.chars().count();
    let ok = (NICK_MIN..=NICK_MAX).contains(&len)
        && nick.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-');
    if ok {
        Ok(nick.to_owned())
    } else {
        Err(IdentityError::InvalidNick)
    }
}

pub struct IdentityService {
    vault: Box<dyn Vault>,
    /// Serializa `create` para impedir duas criações concorrentes.
    create_lock: Mutex<()>,
}

impl IdentityService {
    pub fn new(vault: Box<dyn Vault>) -> Self {
        Self { vault, create_lock: Mutex::new(()) }
    }

    fn load_stored(&self) -> Result<Option<StoredIdentity>, IdentityError> {
        let Some(raw) = self.vault.load()? else {
            return Ok(None);
        };
        let stored: StoredIdentity = serde_json::from_str(&raw).map_err(|_| IdentityError::Corrupted)?;
        if stored.version != RECORD_VERSION {
            return Err(IdentityError::Corrupted);
        }
        Ok(Some(stored))
    }

    pub fn get(&self) -> Result<Option<PublicIdentity>, IdentityError> {
        Ok(self.load_stored()?.as_ref().map(PublicIdentity::from))
    }

    pub fn create(&self, nick: &str) -> Result<PublicIdentity, IdentityError> {
        let nick = validate_nick(nick)?;
        let _guard = self.create_lock.lock().unwrap_or_else(|p| p.into_inner());

        // Um registro corrompido também bloqueia (retorna Err), para nunca
        // sobrescrever silenciosamente uma identidade que possa ser recuperável.
        if self.load_stored()?.is_some() {
            return Err(IdentityError::AlreadyExists);
        }

        let signing_key = SigningKey::generate(&mut OsRng);
        let stored = StoredIdentity {
            version: RECORD_VERSION,
            nick,
            tag: OsRng.gen_range(0..10_000),
            public_key: hex::encode(signing_key.verifying_key().to_bytes()),
            secret_key: hex::encode(signing_key.to_bytes()),
            created_at: SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .map(|d| d.as_secs())
                .unwrap_or(0),
        };

        let json = serde_json::to_string(&stored).map_err(|_| IdentityError::Corrupted)?;
        self.vault.save(&json)?;
        Ok(PublicIdentity::from(&stored))
    }
}

#[tauri::command]
pub fn get_identity(service: State<'_, IdentityService>) -> Result<Option<PublicIdentity>, String> {
    service.get().map_err(|e| e.to_string())
}

#[tauri::command]
pub fn create_identity(service: State<'_, IdentityService>, nick: String) -> Result<PublicIdentity, String> {
    service.create(&nick).map_err(|e| e.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[derive(Default)]
    struct MemoryVault(Mutex<Option<String>>);

    impl Vault for MemoryVault {
        fn load(&self) -> Result<Option<String>, IdentityError> {
            Ok(self.0.lock().unwrap().clone())
        }
        fn save(&self, secret: &str) -> Result<(), IdentityError> {
            *self.0.lock().unwrap() = Some(secret.to_owned());
            Ok(())
        }
    }

    fn service() -> IdentityService {
        IdentityService::new(Box::new(MemoryVault::default()))
    }

    #[test]
    fn nick_validation() {
        assert_eq!(validate_nick("  Juliano ").unwrap(), "Juliano");
        assert!(validate_nick("ab").is_err());
        assert!(validate_nick(&"a".repeat(21)).is_err());
        assert!(validate_nick("com espaço").is_err());
        assert!(validate_nick("nick#1234").is_err());
        assert!(validate_nick("João_99").is_ok());
    }

    #[test]
    fn create_generates_four_digit_tag_and_keys() {
        let svc = service();
        let id = svc.create("Player").unwrap();
        assert_eq!(id.tag.len(), 4);
        assert!(id.tag.chars().all(|c| c.is_ascii_digit()));
        assert_eq!(id.display_name, format!("Player#{}", id.tag));
        assert_eq!(id.public_key.len(), 64);
    }

    #[test]
    fn identity_persists_and_is_not_recreated() {
        let svc = service();
        let first = svc.create("Player").unwrap();
        assert_eq!(svc.get().unwrap(), Some(first));
        assert!(matches!(svc.create("Outro"), Err(IdentityError::AlreadyExists)));
    }

    #[test]
    fn corrupted_record_is_never_overwritten() {
        let vault = MemoryVault::default();
        vault.save("not json").unwrap();
        let svc = IdentityService::new(Box::new(vault));
        assert!(matches!(svc.get(), Err(IdentityError::Corrupted)));
        assert!(matches!(svc.create("Player"), Err(IdentityError::Corrupted)));
    }

    #[test]
    fn serialized_public_identity_has_no_secret() {
        let svc = service();
        let id = svc.create("Player").unwrap();
        let json = serde_json::to_string(&id).unwrap();
        assert!(!json.contains("secret"));
    }
}
