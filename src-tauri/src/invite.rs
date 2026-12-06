//! Link de convite de amigo (v0.3.0).
//!
//! `pta1:` + JSON em base64url. Leva a identidade do host (para o amigo
//! conferir com quem está falando), um token aleatório de 128 bits de uso
//! único, o prazo e, quando o PC consegue falar com os servidores STUN, a
//! "oferta" WebRTC para a conexão pela Internet.

use std::time::{SystemTime, UNIX_EPOCH};

use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use base64::Engine;
use serde::{Deserialize, Serialize};

use crate::auth::PeerId;

pub const PREFIX: &str = "pta1:";
pub const VERSION: u8 = 1;
pub const MAX_LINK_LEN: usize = 16 * 1024;
/// Acima disto o QR Code fica denso demais para a câmera de um celular.
pub const MAX_QR_LEN: usize = 2300;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct InvitePayload {
    pub v: u8,
    /// Host.
    pub h: PeerId,
    /// Token de uso único, 32 caracteres hex.
    pub t: String,
    /// Validade, Unix em milissegundos.
    pub e: u64,
    /// Oferta WebRTC (SDP), ausente se o PC está sem acesso aos servidores STUN.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub o: Option<String>,
}

#[derive(Debug, PartialEq, Eq, thiserror::Error)]
pub enum InviteError {
    #[error("Este não é um link de convite do Play Together Anywhere.")]
    Malformed,
    #[error("Este convite foi criado por uma versão incompatível do app.")]
    Version,
    #[error("Este convite expirou. Peça um novo ao seu amigo.")]
    Expired,
}

pub fn now_ms() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

pub fn encode(p: &InvitePayload) -> String {
    let json = serde_json::to_vec(p).unwrap_or_default();
    format!("{PREFIX}{}", URL_SAFE_NO_PAD.encode(json))
}

pub fn decode(link: &str) -> Result<InvitePayload, InviteError> {
    decode_at(link, now_ms())
}

pub fn decode_at(link: &str, now: u64) -> Result<InvitePayload, InviteError> {
    let link = link.trim();
    if link.len() > MAX_LINK_LEN {
        return Err(InviteError::Malformed);
    }
    let body = link.strip_prefix(PREFIX).ok_or(InviteError::Malformed)?;
    let raw = URL_SAFE_NO_PAD.decode(body).map_err(|_| InviteError::Malformed)?;
    let p: InvitePayload = serde_json::from_slice(&raw).map_err(|_| InviteError::Malformed)?;
    if p.v != VERSION {
        return Err(InviteError::Version);
    }
    if p.h.validate().is_err() || p.t.len() != 32 || !p.t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(InviteError::Malformed);
    }
    if p.o.as_ref().is_some_and(|o| o.len() > MAX_LINK_LEN) {
        return Err(InviteError::Malformed);
    }
    if p.e <= now {
        return Err(InviteError::Expired);
    }
    Ok(p)
}

/// Resposta do amigo para a conexão pela Internet: `pta1a:` + JSON em base64url.
pub const ANSWER_PREFIX: &str = "pta1a:";

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct AnswerPayload {
    pub v: u8,
    /// `invite_hint` do convite, para o host achar o convite certo.
    pub k: String,
    pub s: String,
}

pub fn encode_answer(hint: &str, sdp: &str) -> String {
    let p = AnswerPayload { v: VERSION, k: hint.to_owned(), s: sdp.to_owned() };
    format!("{ANSWER_PREFIX}{}", URL_SAFE_NO_PAD.encode(serde_json::to_vec(&p).unwrap_or_default()))
}

pub fn decode_answer(code: &str) -> Result<AnswerPayload, InviteError> {
    let code = code.trim();
    if code.len() > MAX_LINK_LEN {
        return Err(InviteError::Malformed);
    }
    let body = code.strip_prefix(ANSWER_PREFIX).ok_or(InviteError::Malformed)?;
    let raw = URL_SAFE_NO_PAD.decode(body).map_err(|_| InviteError::Malformed)?;
    let p: AnswerPayload = serde_json::from_slice(&raw).map_err(|_| InviteError::Malformed)?;
    if p.v != VERSION {
        return Err(InviteError::Version);
    }
    Ok(p)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(expires: u64) -> InvitePayload {
        InvitePayload {
            v: VERSION,
            h: PeerId { nick: "Host".into(), tag: "0001".into(), public_key: "ab".repeat(32) },
            t: "cd".repeat(16),
            e: expires,
            o: Some("v=0\r\n".into()),
        }
    }

    #[test]
    fn roundtrip_and_expiry() {
        let p = payload(2_000);
        let link = encode(&p);
        assert!(link.starts_with(PREFIX));
        assert_eq!(decode_at(&link, 1_000).unwrap(), p);
        assert_eq!(decode_at(&link, 2_000), Err(InviteError::Expired));
        assert_eq!(decode_at(&format!("  {link}\n"), 1_000).unwrap(), p, "espaços em volta são ignorados");
    }

    #[test]
    fn rejects_garbage() {
        let good = encode(&payload(2_000));
        for bad in [
            "".to_string(),
            "http://x".to_string(),
            "pta1:".to_string(),
            "pta1:!!!".to_string(),
            format!("pta1:{}", URL_SAFE_NO_PAD.encode("{}")),
            "pta1:".to_string() + &"A".repeat(MAX_LINK_LEN),
        ] {
            assert_eq!(decode_at(&bad, 1).unwrap_err(), InviteError::Malformed, "{bad:.30}");
        }
        let mut wrong_version = payload(2_000);
        wrong_version.v = 9;
        assert_eq!(decode_at(&encode(&wrong_version), 1), Err(InviteError::Version));
        let mut bad_token = payload(2_000);
        bad_token.t = "xyz".into();
        assert_eq!(decode_at(&encode(&bad_token), 1), Err(InviteError::Malformed));
        let mut bad_host = payload(2_000);
        bad_host.h.public_key = "00".into();
        assert_eq!(decode_at(&encode(&bad_host), 1), Err(InviteError::Malformed));
        assert!(decode_at(&good, 1).is_ok());
    }

    #[test]
    fn answer_roundtrip() {
        let code = encode_answer("0123456789abcdef", "v=0\r\n");
        let a = decode_answer(&code).unwrap();
        assert_eq!((a.k.as_str(), a.s.as_str()), ("0123456789abcdef", "v=0\r\n"));
        assert!(decode_answer("pta1:abc").is_err());
    }
}
