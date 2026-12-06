//! Descoberta na rede local por UDP broadcast (v0.3.0).
//!
//! Antes de tentar a Internet, o app do amigo grita "quem tem este convite?"
//! na porta UDP `DISCOVERY_PORT`. Se o PC host estiver na mesma rede, ele
//! responde com a própria chave pública e a porta do servidor. O amigo então
//! conecta direto pelo IP de onde veio a resposta ("LAN Direta").
//!
//! A pergunta traz só um hash curto do convite (`invite_hint`), nunca o token.
//! O host só responde a convites ativos, então varrer a rede não revela nada.
//! A resposta não é confiável por si só: quem conecta ainda confere a assinatura
//! do host no diálogo de `auth.rs`.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::server::lan_hosts;

pub const DISCOVERY_PORT: u16 = 47810;
const MAX_DATAGRAM: usize = 512;
/// Respostas por segundo, no total: impede que o PC seja usado para refletir tráfego.
const MAX_REPLIES_PER_SEC: u32 = 20;
const RESEND_AFTER: Duration = Duration::from_millis(600);

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Probe {
    pub pta: u8,
    /// `invite_hint` do convite.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<String>,
    /// Chave pública do host, para reconectar sem convite (par já confiável).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub host_key: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Reply {
    pub pta: u8,
    pub key: String,
    pub port: u16,
}

/// Quem sabe responder às perguntas (o `PeerService`).
pub trait Responder: Send + Sync + 'static {
    fn answer(&self, probe: &Probe) -> Option<Reply>;
}

pub struct DiscoveryResponder {
    #[cfg_attr(not(test), allow(dead_code))]
    port: u16,
}

impl DiscoveryResponder {
    /// Abre o socket e responde numa thread própria. Se a porta estiver ocupada
    /// (outra cópia do app), retorna o erro: a conexão pela Internet segue funcionando.
    pub fn start(port: u16, responder: Arc<dyn Responder>) -> std::io::Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, port))?;
        let port = socket.local_addr()?.port();
        thread::Builder::new().name("lan-discovery".into()).spawn(move || {
            let mut buf = [0u8; MAX_DATAGRAM];
            let mut window = Instant::now();
            let mut replies = 0u32;
            loop {
                let Ok((n, src)) = socket.recv_from(&mut buf) else {
                    // No Windows, um ICMP de "porta fechada" vira erro aqui. Evita girar à toa.
                    thread::sleep(Duration::from_millis(5));
                    continue;
                };
                if window.elapsed() >= Duration::from_secs(1) {
                    window = Instant::now();
                    replies = 0;
                }
                if replies >= MAX_REPLIES_PER_SEC {
                    continue;
                }
                let Ok(probe) = serde_json::from_slice::<Probe>(&buf[..n]) else { continue };
                if probe.pta != 1 {
                    continue;
                }
                if let Some(reply) = responder.answer(&probe) {
                    replies += 1;
                    if let Ok(bytes) = serde_json::to_vec(&reply) {
                        let _ = socket.send_to(&bytes, src);
                    }
                }
            }
        })?;
        Ok(Self { port })
    }

    #[cfg(test)]
    pub fn port(&self) -> u16 {
        self.port
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Found {
    pub addr: SocketAddr,
    pub key: String,
}

/// Pergunta na rede local e devolve o primeiro host que responder com a chave
/// esperada. Bloqueia por até `timeout`: chame de `spawn_blocking`.
///
/// O pacote sai por cada interface privada (o Windows só usa a rota padrão
/// para o broadcast global) e também para `127.0.0.1`, para o caso de os dois
/// apps estarem no mesmo PC.
pub fn probe(port: u16, probe: &Probe, expected_key: &str, timeout: Duration) -> Option<Found> {
    let msg = serde_json::to_vec(probe).ok()?;
    let mut sockets = Vec::new();
    for host in lan_hosts() {
        if let Ok(ip) = host.parse::<Ipv4Addr>() {
            if let Ok(s) = UdpSocket::bind((ip, 0)) {
                sockets.push(s);
            }
        }
    }
    if let Ok(s) = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)) {
        sockets.push(s);
    }
    for s in &sockets {
        let _ = s.set_broadcast(true);
        let _ = s.set_nonblocking(true);
    }

    let send_all = |sockets: &[UdpSocket]| {
        for s in sockets {
            let _ = s.send_to(&msg, (Ipv4Addr::BROADCAST, port));
            let _ = s.send_to(&msg, (Ipv4Addr::LOCALHOST, port));
        }
    };
    send_all(&sockets);

    let start = Instant::now();
    let mut resent = false;
    let mut buf = [0u8; MAX_DATAGRAM];
    while start.elapsed() < timeout {
        for s in &sockets {
            while let Ok((n, src)) = s.recv_from(&mut buf) {
                let Ok(reply) = serde_json::from_slice::<Reply>(&buf[..n]) else { continue };
                if reply.pta == 1 && reply.port != 0 && reply.key == expected_key {
                    return Some(Found { addr: SocketAddr::new(src.ip(), reply.port), key: reply.key });
                }
            }
        }
        if !resent && start.elapsed() >= RESEND_AFTER {
            resent = true;
            send_all(&sockets);
        }
        thread::sleep(Duration::from_millis(15));
    }
    None
}

/// `true` se o endereço é do PC onde o app roda ou de uma rede privada.
pub fn is_local_or_private(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => v4.is_loopback() || v4.is_private() || v4.is_link_local(),
        IpAddr::V6(v6) => v6.is_loopback(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixed {
        hint: String,
        key: String,
        port: u16,
    }

    impl Responder for Fixed {
        fn answer(&self, p: &Probe) -> Option<Reply> {
            (p.hint.as_deref() == Some(self.hint.as_str())).then(|| Reply { pta: 1, key: self.key.clone(), port: self.port })
        }
    }

    fn probe_for(hint: &str) -> Probe {
        Probe { pta: 1, hint: Some(hint.into()), host_key: None }
    }

    #[test]
    fn finds_a_host_with_the_right_invite_only() {
        let key = "ab".repeat(32);
        let r = DiscoveryResponder::start(
            0,
            Arc::new(Fixed { hint: "0123456789abcdef".into(), key: key.clone(), port: 47801 }),
        )
        .unwrap();
        let found = probe(r.port(), &probe_for("0123456789abcdef"), &key, Duration::from_secs(3)).expect("deveria achar");
        assert_eq!(found.addr.port(), 47801);
        assert!(is_local_or_private(found.addr.ip()));

        // Convite desconhecido: o host fica em silêncio.
        assert!(probe(r.port(), &probe_for("ffffffffffffffff"), &key, Duration::from_millis(800)).is_none());
        // Resposta com chave diferente da esperada é descartada.
        assert!(probe(r.port(), &probe_for("0123456789abcdef"), &"cd".repeat(32), Duration::from_millis(800)).is_none());
    }

    #[test]
    fn garbage_datagrams_do_not_break_the_responder() {
        let key = "ab".repeat(32);
        let r = DiscoveryResponder::start(0, Arc::new(Fixed { hint: "0123456789abcdef".into(), key: key.clone(), port: 1 })).unwrap();
        let s = UdpSocket::bind("127.0.0.1:0").unwrap();
        for junk in [&b""[..], b"\xff\xfe", b"{\"pta\":2}", b"{\"nada\":1}", &[b'x'; 400]] {
            s.send_to(junk, ("127.0.0.1", r.port())).unwrap();
        }
        assert!(probe(r.port(), &probe_for("0123456789abcdef"), &key, Duration::from_secs(3)).is_some());
    }
}
