//! Autenticação por Nick#ID entre dois aparelhos (v0.3.0).
//!
//! O mesmo diálogo vale para os dois transportes (WebSocket na LAN e canal de
//! dados WebRTC pela Internet):
//!
//! 1. cliente -> host: `hello` com um nonce aleatório do cliente;
//! 2. host -> cliente: `challenge` com o nonce do host, a identidade do host e
//!    a assinatura do host sobre os dois nonces. O cliente confere que a chave
//!    é a do convite, então não adianta alguém se passar pelo host;
//! 3. cliente -> host: `joinRequest` com o Nick#ID, a chave pública, a prova de
//!    que conhece o convite e a assinatura Ed25519 sobre tudo isso e sobre o
//!    nonce do host (sem repetição possível: o nonce muda a cada conexão);
//! 4. host -> cliente: `pending` (esperando o dono do PC), depois `welcome`
//!    (aceito) ou `rejected`.
//!
//! O token do convite nunca trafega: só `SHA-256(token | nonce)`.
//! Os campos assinados são separados por `|`, caractere que o Nick não aceita.

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::identity::{validate_nick, verify_signature, PublicIdentity};

pub const DOMAIN_HOST: &str = "pta-host-v1";
pub const DOMAIN_JOIN: &str = "pta-join-v1";
pub const NONCE_HEX_LEN: usize = 32;

/// Identidade pública de um dos lados.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct PeerId {
    pub nick: String,
    pub tag: String,
    pub public_key: String,
}

impl PeerId {
    pub fn display(&self) -> String {
        format!("{}#{}", self.nick, self.tag)
    }

    /// Primeiros 16 caracteres da chave, como no painel "Sua identidade".
    pub fn fingerprint(&self) -> String {
        self.public_key.chars().take(16).collect()
    }

    /// Confere o formato. Dados vindos da rede nunca são confiáveis.
    pub fn validate(&self) -> Result<(), &'static str> {
        if validate_nick(&self.nick).map(|n| n == self.nick).unwrap_or(false)
            && self.tag.len() == 4
            && self.tag.bytes().all(|b| b.is_ascii_digit())
            && self.public_key.len() == 64
            // Só minúsculas: a mesma chave não pode aparecer com duas grafias.
            && self.public_key.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
        {
            Ok(())
        } else {
            Err("Identidade inválida.")
        }
    }
}

impl From<&PublicIdentity> for PeerId {
    fn from(p: &PublicIdentity) -> Self {
        PeerId { nick: p.nick.clone(), tag: p.tag.clone(), public_key: p.public_key.clone() }
    }
}

pub fn valid_nonce(n: &str) -> bool {
    n.len() == NONCE_HEX_LEN && n.bytes().all(|b| b.is_ascii_hexdigit())
}

pub fn new_nonce() -> String {
    use rand::RngCore;
    let mut b = [0u8; NONCE_HEX_LEN / 2];
    rand::rngs::OsRng.fill_bytes(&mut b);
    hex::encode(b)
}

/// `SHA-256("pta-invite-v1|token|nonce")` em hex.
pub fn invite_proof(token: &str, nonce: &str) -> String {
    let mut h = Sha256::new();
    h.update(format!("pta-invite-v1|{token}|{nonce}"));
    hex::encode(h.finalize())
}

/// Identificador público do convite, usado só na descoberta por broadcast
/// (não revela o token: é um hash dele).
pub fn invite_hint(token: &str) -> String {
    let mut h = Sha256::new();
    h.update(format!("pta-disc-v1|{token}"));
    hex::encode(&h.finalize()[..8])
}

pub fn host_message(client_nonce: &str, host_nonce: &str, host: &PeerId) -> Vec<u8> {
    format!(
        "{DOMAIN_HOST}|{client_nonce}|{host_nonce}|{}|{}|{}",
        host.nick, host.tag, host.public_key
    )
    .into_bytes()
}

/// `proof` é vazio quando o cliente se apresenta sem convite (par já confiável).
pub fn join_message(host_nonce: &str, proof: &str, id: &PeerId) -> Vec<u8> {
    format!("{DOMAIN_JOIN}|{host_nonce}|{proof}|{}|{}|{}", id.nick, id.tag, id.public_key).into_bytes()
}

pub fn verify_host(client_nonce: &str, host_nonce: &str, host: &PeerId, signature: &str) -> bool {
    host.validate().is_ok()
        && valid_nonce(host_nonce)
        && verify_signature(&host.public_key, &host_message(client_nonce, host_nonce, host), signature)
}

pub fn verify_join(host_nonce: &str, proof: &str, id: &PeerId, signature: &str) -> bool {
    id.validate().is_ok() && verify_signature(&id.public_key, &join_message(host_nonce, proof, id), signature)
}

/// Mensagens de controle em JSON (texto). Os pacotes de entrada são binários.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(tag = "type", rename_all = "camelCase")]
pub enum Msg {
    #[serde(rename_all = "camelCase")]
    Hello { client_nonce: String },
    #[serde(rename_all = "camelCase")]
    Challenge { nonce: String, host: PeerId, signature: String },
    #[serde(rename_all = "camelCase")]
    JoinRequest { id: PeerId, proof: String, signature: String },
    Pending,
    #[serde(rename_all = "camelCase")]
    Rejected { reason: String },
    // Mensagens que o hub já envia aos controles de celular (ver `ServerMsg`).
    #[serde(rename_all = "camelCase")]
    Welcome {
        slot: u8,
        #[serde(default)]
        resume: String,
        #[serde(default)]
        pad_error: Option<String>,
        /// (v0.5.5) Modo real do controle virtual no PC do dono da sala (ausente em versões antigas).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        mode: Option<String>,
        /// (v0.5.5) Por que o PC escolheu o modo (`controllers::MODE_REASON_*`).
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Slot { slot: u8 },
    #[serde(rename_all = "camelCase")]
    Mode {
        mode: String,
        #[serde(default)]
        pad_error: Option<String>,
        /// (v0.5.5) Com motivo, o PC mudou o modo no lugar do aparelho.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        reason: Option<String>,
    },
    Kicked { reason: String },
    Error { code: String, message: String },
    // Transmissão de tela (v0.4.0), nos dois sentidos, depois de autenticado.
    // Ver `stream/mod.rs`.
    /// Quem transmite -> quem assiste: oferta WebRTC (SDP completo).
    StreamOffer { sid: u32, sdp: String },
    /// Quem assiste -> quem transmite.
    StreamAnswer { sid: u32, sdp: String },
    /// Quem transmite -> quem assiste: a transmissão `sid` acabou para todos.
    StreamStop {
        sid: u32,
        #[serde(default)]
        reason: String,
    },
    /// Quem assiste -> quem transmite: saiu ou recusou. A transmissão continua
    /// para os outros, e dá para voltar com `streamJoin`.
    StreamLeave {
        sid: u32,
        #[serde(default)]
        reason: String,
    },
    /// Quem assiste -> quem transmite: quer (voltar a) assistir; a resposta é um `streamOffer` novo.
    StreamJoin { sid: u32 },
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::identity::test_identity;

    fn id(svc: &crate::identity::IdentityService) -> PeerId {
        PeerId::from(&svc.get().unwrap().unwrap())
    }

    #[test]
    fn join_signature_binds_nonce_proof_and_identity() {
        let alice = test_identity("Alice");
        let ida = id(&alice);
        let nonce = new_nonce();
        let proof = invite_proof("token", &nonce);
        let sig = alice.sign(&join_message(&nonce, &proof, &ida)).unwrap();
        assert!(verify_join(&nonce, &proof, &ida, &sig));
        // Outro nonce (repetição), outra prova ou outro nick invalidam.
        assert!(!verify_join(&new_nonce(), &proof, &ida, &sig));
        assert!(!verify_join(&nonce, &invite_proof("outro", &nonce), &ida, &sig));
        let mut forged = ida.clone();
        forged.nick = "Bruno".into();
        assert!(!verify_join(&nonce, &proof, &forged, &sig));
    }

    #[test]
    fn host_signature_binds_both_nonces() {
        let host = test_identity("Host");
        let idh = id(&host);
        let (cn, hn) = (new_nonce(), new_nonce());
        let sig = host.sign(&host_message(&cn, &hn, &idh)).unwrap();
        assert!(verify_host(&cn, &hn, &idh, &sig));
        assert!(!verify_host(&new_nonce(), &hn, &idh, &sig));
    }

    #[test]
    fn peer_id_rejects_bad_formats() {
        let good = id(&test_identity("Alice"));
        assert!(good.validate().is_ok());
        for bad in [
            PeerId { nick: "a|b".into(), ..good.clone() },
            PeerId { nick: " Alice".into(), ..good.clone() },
            PeerId { tag: "12".into(), ..good.clone() },
            PeerId { tag: "12ab".into(), ..good.clone() },
            PeerId { public_key: "abcd".into(), ..good.clone() },
            PeerId { public_key: good.public_key.to_uppercase(), ..good.clone() },
        ] {
            assert!(bad.validate().is_err(), "{bad:?}");
        }
    }

    #[test]
    fn proof_depends_on_token_and_nonce() {
        let n = new_nonce();
        assert_ne!(invite_proof("a", &n), invite_proof("b", &n));
        assert_ne!(invite_proof("a", &n), invite_proof("a", &new_nonce()));
        assert_ne!(invite_hint("a"), invite_hint("b"));
        assert_eq!(invite_hint("a").len(), 16);
    }

    #[test]
    fn messages_roundtrip_as_json() {
        let m = Msg::Welcome { slot: 2, resume: String::new(), pad_error: None, mode: None, reason: None };
        let json = serde_json::to_string(&m).unwrap();
        assert!(json.contains("\"type\":\"welcome\"") && json.contains("padError"));
        assert_eq!(serde_json::from_str::<Msg>(&json).unwrap(), m);
        // O que o hub envia aos celulares é lido pelo cliente sem alterações.
        let hub_msg = r#"{"type":"welcome","slot":1,"resume":"ab","padError":null}"#;
        assert!(matches!(serde_json::from_str::<Msg>(hub_msg).unwrap(), Msg::Welcome { slot: 1, .. }));
        // (v0.5.5) O welcome do hub com o modo escolhido pelo PC (XInput cheio).
        let forced = crate::controllers::ServerMsg::Welcome {
            slot: 4,
            resume: String::new(),
            pad_error: None,
            mode: crate::gamepad::PadKind::Dinput,
            reason: Some(crate::controllers::MODE_REASON_XINPUT_FULL.into()),
        };
        let parsed = serde_json::from_str::<Msg>(&serde_json::to_string(&forced).unwrap()).unwrap();
        let Msg::Welcome { mode, reason, .. } = parsed else { panic!("esperava welcome") };
        assert_eq!((mode.as_deref(), reason.as_deref()), (Some("dinput"), Some("xinputFull")));
        assert!(serde_json::from_str::<Msg>(r#"{"type":"nope"}"#).is_err());
    }
}
