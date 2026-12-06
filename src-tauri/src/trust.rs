//! Pares confiáveis, guardados localmente (v0.3.0).
//!
//! Dois cadastros num único arquivo JSON na pasta de dados do app:
//! - `peers`: amigos que o dono do PC marcou como "confiar". Eles entram sem
//!   precisar do cartão "Aceitar / Recusar" (a assinatura continua sendo
//!   conferida a cada conexão);
//! - `hosts`: salas em que esta pessoa já entrou, para reconectar rápido na LAN.
//!
//! Só há chaves públicas aqui, nada secreto. O arquivo é gravado de forma
//! atômica (arquivo temporário e renomeação). Um arquivo ilegível é guardado
//! como `.corrupt` e o app segue com a lista vazia, em vez de falhar.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use crate::auth::PeerId;

const FILE_VERSION: u32 = 1;
const MAX_ENTRIES: usize = 500;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct TrustedPeer {
    pub id: PeerId,
    pub added_at: u64,
    pub last_seen: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct KnownHost {
    pub id: PeerId,
    pub last_seen: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct TrustFile {
    version: u32,
    #[serde(default)]
    peers: Vec<TrustedPeer>,
    #[serde(default)]
    hosts: Vec<KnownHost>,
}

pub struct TrustStore {
    path: Option<PathBuf>,
    data: Mutex<TrustFile>,
}

fn now_s() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

impl TrustStore {
    /// Abre (ou cria) o arquivo em `path`.
    pub fn open(path: PathBuf) -> Self {
        let data = match fs::read_to_string(&path) {
            Ok(raw) => match serde_json::from_str::<TrustFile>(&raw) {
                Ok(f) if f.version == FILE_VERSION => f,
                _ => {
                    let _ = fs::rename(&path, path.with_extension("corrupt"));
                    TrustFile { version: FILE_VERSION, ..Default::default() }
                }
            },
            Err(_) => TrustFile { version: FILE_VERSION, ..Default::default() },
        };
        Self { path: Some(path), data: Mutex::new(data) }
    }

    /// Sem arquivo: nada é gravado (testes).
    #[cfg(test)]
    pub fn in_memory() -> Self {
        Self { path: None, data: Mutex::new(TrustFile { version: FILE_VERSION, ..Default::default() }) }
    }

    fn lock(&self) -> MutexGuard<'_, TrustFile> {
        self.data.lock().unwrap_or_else(|p| p.into_inner())
    }

    fn persist(&self, data: &TrustFile) -> io::Result<()> {
        let Some(path) = &self.path else { return Ok(()) };
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let tmp = path.with_extension("tmp");
        fs::write(&tmp, serde_json::to_vec_pretty(data).map_err(io::Error::other)?)?;
        replace_file(&tmp, path)
    }

    // ----- amigos confiáveis -----

    /// Só é confiável se a chave E o Nick#ID forem os mesmos de quando foi salvo.
    pub fn trusted(&self, id: &PeerId) -> bool {
        self.lock().peers.iter().any(|p| p.id == *id)
    }

    pub fn peers(&self) -> Vec<TrustedPeer> {
        self.lock().peers.clone()
    }

    pub fn trust(&self, id: &PeerId) -> io::Result<()> {
        let mut d = self.lock();
        let now = now_s();
        // Uma chave tem um único registro; Nick novo para a mesma chave atualiza.
        d.peers.retain(|p| p.id.public_key != id.public_key);
        if d.peers.len() >= MAX_ENTRIES {
            return Err(io::Error::other("Lista de amigos confiáveis cheia."));
        }
        d.peers.push(TrustedPeer { id: id.clone(), added_at: now, last_seen: now });
        self.persist(&d)
    }

    pub fn untrust(&self, public_key: &str) -> io::Result<bool> {
        let mut d = self.lock();
        let before = d.peers.len();
        d.peers.retain(|p| p.id.public_key != public_key);
        let removed = d.peers.len() != before;
        if removed {
            self.persist(&d)?;
        }
        Ok(removed)
    }

    pub fn touch_peer(&self, public_key: &str) {
        let mut d = self.lock();
        if let Some(p) = d.peers.iter_mut().find(|p| p.id.public_key == public_key) {
            p.last_seen = now_s();
            let _ = self.persist(&d);
        }
    }

    // ----- salas conhecidas (lado do cliente) -----

    pub fn hosts(&self) -> Vec<KnownHost> {
        self.lock().hosts.clone()
    }

    pub fn remember_host(&self, id: &PeerId) -> io::Result<()> {
        let mut d = self.lock();
        d.hosts.retain(|h| h.id.public_key != id.public_key);
        d.hosts.truncate(MAX_ENTRIES - 1);
        d.hosts.push(KnownHost { id: id.clone(), last_seen: now_s() });
        self.persist(&d)
    }

    pub fn forget_host(&self, public_key: &str) -> io::Result<bool> {
        let mut d = self.lock();
        let before = d.hosts.len();
        d.hosts.retain(|h| h.id.public_key != public_key);
        let removed = d.hosts.len() != before;
        if removed {
            self.persist(&d)?;
        }
        Ok(removed)
    }
}

/// `rename` não sobrescreve no Windows em todos os casos antigos; remove antes se preciso.
fn replace_file(tmp: &Path, dest: &Path) -> io::Result<()> {
    match fs::rename(tmp, dest) {
        Ok(()) => Ok(()),
        Err(_) if dest.exists() => {
            fs::remove_file(dest)?;
            fs::rename(tmp, dest)
        }
        Err(e) => Err(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(nick: &str, key: char) -> PeerId {
        PeerId { nick: nick.into(), tag: "0042".into(), public_key: key.to_string().repeat(64) }
    }

    fn temp_path(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("pta-trust-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("trust.json")
    }

    #[test]
    fn trust_requires_same_key_and_name_and_survives_restart() {
        let path = temp_path("persist");
        let store = TrustStore::open(path.clone());
        let ana = id("Ana", 'a');
        assert!(!store.trusted(&ana));
        store.trust(&ana).unwrap();
        assert!(store.trusted(&ana));
        // Mesma chave com outro nome, ou mesmo nome com outra chave, não passa.
        assert!(!store.trusted(&id("Outro", 'a')));
        assert!(!store.trusted(&id("Ana", 'b')));

        let reopened = TrustStore::open(path.clone());
        assert!(reopened.trusted(&ana));
        assert!(reopened.untrust(&ana.public_key).unwrap());
        assert!(!TrustStore::open(path.clone()).trusted(&ana));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn same_key_keeps_a_single_record() {
        let store = TrustStore::in_memory();
        store.trust(&id("Ana", 'a')).unwrap();
        store.trust(&id("Ana2", 'a')).unwrap();
        assert_eq!(store.peers().len(), 1);
        assert_eq!(store.peers()[0].id.nick, "Ana2");
    }

    #[test]
    fn corrupt_file_is_set_aside_not_fatal() {
        let path = temp_path("corrupt");
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, "{ não é json").unwrap();
        let store = TrustStore::open(path.clone());
        assert!(store.peers().is_empty());
        assert!(path.with_extension("corrupt").exists());
        store.trust(&id("Ana", 'a')).unwrap();
        assert!(TrustStore::open(path.clone()).trusted(&id("Ana", 'a')));
        let _ = fs::remove_dir_all(path.parent().unwrap());
    }

    #[test]
    fn known_hosts_are_remembered_and_forgotten() {
        let store = TrustStore::in_memory();
        let h = id("Sala", 'c');
        store.remember_host(&h).unwrap();
        store.remember_host(&h).unwrap();
        assert_eq!(store.hosts().len(), 1);
        assert!(store.forget_host(&h.public_key).unwrap());
        assert!(!store.forget_host(&h.public_key).unwrap());
    }
}
