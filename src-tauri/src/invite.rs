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
    /// (v0.5.4) A mesma oferta comprimida (DEFLATE + base64url), usada só no QR Code.
    /// Versões antigas ignoram este campo e o convite vale para elas só na rede local.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub z: Option<String>,
}

/// (v0.5.4) O que o QR Code do convite permite.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum QrScope {
    /// O QR Code tem o convite inteiro (rede local e Internet).
    Full,
    /// Para caber no QR Code, a oferta da Internet ficou de fora: vale na mesma rede local.
    /// O link copiado continua completo.
    Lan,
}

/// (v0.5.4) Texto do QR Code do convite, sempre dentro de `MAX_QR_LEN`:
/// 1. o link completo, se couber;
/// 2. senão, o link com a oferta comprimida (`z`), se couber;
/// 3. senão, o link sem oferta (só rede local), que sempre cabe.
///
/// Antes, um link longo (oferta com muitos candidatos de rede) simplesmente ficava sem QR Code.
pub fn qr_text(p: &InvitePayload) -> (String, QrScope) {
    let full = encode(p);
    if full.len() <= MAX_QR_LEN {
        return (full, QrScope::Full);
    }
    if let Some(sdp) = &p.o {
        let compact = InvitePayload { o: None, z: Some(compress_sdp(sdp)), ..p.clone() };
        let link = encode(&compact);
        if link.len() <= MAX_QR_LEN {
            return (link, QrScope::Full);
        }
    }
    (encode(&InvitePayload { o: None, z: None, ..p.clone() }), QrScope::Lan)
}

/// (v0.5.4) Maior oferta aceita depois de descomprimir (a mesma do link sem compressão).
/// Limitar a saída impede uma "bomba de compressão" (poucos bytes que viram gigabytes).
pub const MAX_SDP_LEN: usize = MAX_LINK_LEN;

pub fn compress_sdp(sdp: &str) -> String {
    URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(sdp.as_bytes(), 10))
}

pub fn decompress_sdp(z: &str) -> Option<String> {
    if z.len() > MAX_LINK_LEN {
        return None;
    }
    let raw = URL_SAFE_NO_PAD.decode(z).ok()?;
    let out = miniz_oxide::inflate::decompress_to_vec_with_limit(&raw, MAX_SDP_LEN).ok()?;
    String::from_utf8(out).ok().filter(|s| !s.is_empty())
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
    let mut p: InvitePayload = serde_json::from_slice(&raw).map_err(|_| InviteError::Malformed)?;
    if p.v != VERSION {
        return Err(InviteError::Version);
    }
    if p.h.validate().is_err() || p.t.len() != 32 || !p.t.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(InviteError::Malformed);
    }
    // (v0.5.4) Oferta comprimida do QR Code: vira a oferta normal. As duas juntas não valem.
    if let Some(z) = p.z.take() {
        if p.o.is_some() {
            return Err(InviteError::Malformed);
        }
        p.o = Some(decompress_sdp(&z).ok_or(InviteError::Malformed)?);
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
            z: None,
        }
    }

    /// Uma oferta realista e longa: muitos candidatos de rede (várias placas, IPv6, VPN).
    fn long_sdp() -> String {
        let mut s = String::from(
            "v=0\r\no=- 1234567890123456789 2 IN IP4 127.0.0.1\r\ns=-\r\nt=0 0\r\na=group:BUNDLE 0\r\n\
             a=msid-semantic: WMS\r\nm=application 9 UDP/DTLS/SCTP webrtc-datachannel\r\nc=IN IP4 0.0.0.0\r\n\
             a=ice-ufrag:abcdEFGH\r\na=ice-pwd:0123456789abcdefghijklmnop\r\na=fingerprint:sha-256 ",
        );
        s.push_str(&(0..32).map(|i| format!("{i:02X}")).collect::<Vec<_>>().join(":"));
        s.push_str("\r\na=setup:actpass\r\na=mid:0\r\na=sctp-port:5000\r\n");
        for i in 0..12u32 {
            s.push_str(&format!(
                "a=candidate:{} 1 udp {} 192.168.{}.{} {} typ host\r\na=candidate:{} 1 udp {} 2001:db8::{:x} {} typ srflx raddr 0.0.0.0 rport 0\r\n",
                1000 + i,
                2_130_706_431 - i,
                i % 4,
                10 + i,
                50_000 + i,
                2000 + i,
                1_694_498_815 - i,
                i,
                51_000 + i
            ));
        }
        s
    }

    /// (v0.5.4) REGRESSÃO do QR Code: com uma oferta longa o link passava do limite e o convite
    /// ficava sem QR Code. Agora o QR Code sempre existe e o link copiado continua completo.
    #[test]
    fn long_invites_still_get_a_qr_code_and_keep_the_full_link() {
        let mut p = payload(2_000);
        p.o = Some(long_sdp());
        let full = encode(&p);
        assert!(full.len() > MAX_QR_LEN, "o cenário precisa estourar o QR Code ({} chars)", full.len());
        let (qr, scope) = qr_text(&p);
        assert!(qr.len() <= MAX_QR_LEN, "{}", qr.len());
        assert_eq!(scope, QrScope::Full, "comprimida, a oferta cabe no QR Code");
        // O QR Code abre o mesmo convite, com a mesma oferta.
        assert_eq!(decode_at(&qr, 1_000).unwrap(), p);
        assert_eq!(decode_at(&full, 1_000).unwrap(), p, "o link copiado não mudou");

        // Oferta que nem comprimida cabe: o QR Code vale para a rede local.
        let mut huge = payload(2_000);
        // Texto sem repetição (xorshift): a compressão quase não ajuda.
        let mut x: u32 = 0x9E37_79B9;
        let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
        huge.o = Some(
            (0..4000)
                .map(|_| {
                    x ^= x << 13;
                    x ^= x >> 17;
                    x ^= x << 5;
                    char::from(alphabet[(x % 64) as usize])
                })
                .collect(),
        );
        let (qr, scope) = qr_text(&huge);
        assert_eq!(scope, QrScope::Lan);
        assert!(qr.len() <= MAX_QR_LEN);
        let lan = decode_at(&qr, 1_000).unwrap();
        assert_eq!((lan.o, lan.t, lan.h), (None, huge.t.clone(), huge.h.clone()));

        // Convite curto: o QR Code é o próprio link.
        let short = payload(2_000);
        assert_eq!(qr_text(&short), (encode(&short), QrScope::Full));
    }

    /// (v0.5.4) Segurança da oferta comprimida: lixo, "bomba de compressão" e o par `o` + `z`
    /// são recusados sem travar nem gastar memória sem limite.
    #[test]
    fn compressed_offers_are_validated() {
        let with_z = |z: &str, o: Option<&str>| {
            let mut p = payload(2_000);
            p.o = o.map(str::to_owned);
            p.z = Some(z.to_owned());
            encode(&p)
        };
        assert_eq!(decode_at(&with_z("!!!", None), 1), Err(InviteError::Malformed), "base64 inválido");
        assert_eq!(decode_at(&with_z("AAAA", None), 1), Err(InviteError::Malformed), "não é DEFLATE");
        let ok = compress_sdp("v=0\r\n");
        assert_eq!(decode_at(&with_z(&ok, Some("v=0\r\n")), 1), Err(InviteError::Malformed), "oferta em dobro");
        // 2 MB de zeros comprimem para poucos KB: a descompressão para no limite.
        let bomb = URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(&vec![b'0'; 2 * 1024 * 1024], 10));
        assert!(bomb.len() < MAX_LINK_LEN);
        assert_eq!(decompress_sdp(&bomb), None);
        assert_eq!(decode_at(&with_z(&bomb, None), 1), Err(InviteError::Malformed));
        // Texto que não é UTF-8.
        let bin = URL_SAFE_NO_PAD.encode(miniz_oxide::deflate::compress_to_vec(&[0xFF, 0xFE, 0x00], 6));
        assert_eq!(decompress_sdp(&bin), None);
        assert_eq!(decompress_sdp(&ok).as_deref(), Some("v=0\r\n"));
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
