//! Canal de mensagens independente do transporte.
//!
//! A sessão de convite (`peers.rs`, `friend.rs`) só conhece `Channel`: um par
//! de filas de `Frame`. Cada transporte (WebSocket na LAN, canal de dados do
//! WebRTC na Internet) tem um adaptador que liga a rede às filas. Soltar o
//! `tx` fecha a conexão; o `rx` termina quando o outro lado fecha.

use std::sync::{Arc, Mutex};

use axum::extract::ws::{Message as AxMsg, WebSocket};
use futures_util::{SinkExt, StreamExt};
use tokio::sync::mpsc::{unbounded_channel, UnboundedReceiver, UnboundedSender};
use tokio_tungstenite::tungstenite::Message as TgMsg;
use webrtc::data_channel::data_channel_message::DataChannelMessage;
use webrtc::data_channel::RTCDataChannel;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Frame {
    Text(String),
    Binary(Vec<u8>),
}

pub struct Channel {
    pub tx: UnboundedSender<Frame>,
    pub rx: UnboundedReceiver<Frame>,
}

/// Dois `Channel` ligados um ao outro, em memória (usado nos testes).
#[cfg(test)]
pub fn memory_pair() -> (Channel, Channel) {
    let (a_tx, b_rx) = unbounded_channel();
    let (b_tx, a_rx) = unbounded_channel();
    (Channel { tx: a_tx, rx: a_rx }, Channel { tx: b_tx, rx: b_rx })
}

/// WebSocket aceito pelo servidor LAN (axum).
pub fn from_axum(socket: WebSocket) -> Channel {
    let (mut sink, mut stream) = socket.split();
    let (in_tx, in_rx) = unbounded_channel();
    let (out_tx, mut out_rx) = unbounded_channel::<Frame>();
    tokio::spawn(async move {
        while let Some(f) = out_rx.recv().await {
            let m = match f {
                Frame::Text(t) => AxMsg::Text(t),
                Frame::Binary(b) => AxMsg::Binary(b),
            };
            if sink.send(m).await.is_err() {
                return;
            }
        }
        let _ = sink.send(AxMsg::Close(None)).await;
    });
    tokio::spawn(async move {
        while let Some(Ok(m)) = stream.next().await {
            let f = match m {
                AxMsg::Text(t) => Frame::Text(t),
                AxMsg::Binary(b) => Frame::Binary(b),
                AxMsg::Close(_) => break,
                _ => continue,
            };
            if in_tx.send(f).is_err() {
                break;
            }
        }
    });
    Channel { tx: out_tx, rx: in_rx }
}

/// WebSocket aberto por nós (lado do cliente, LAN).
pub fn from_tungstenite<S>(ws: tokio_tungstenite::WebSocketStream<S>) -> Channel
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    let (mut sink, mut stream) = ws.split();
    let (in_tx, in_rx) = unbounded_channel();
    let (out_tx, mut out_rx) = unbounded_channel::<Frame>();
    tokio::spawn(async move {
        while let Some(f) = out_rx.recv().await {
            let m = match f {
                Frame::Text(t) => TgMsg::Text(t),
                Frame::Binary(b) => TgMsg::Binary(b),
            };
            if sink.send(m).await.is_err() {
                return;
            }
        }
        let _ = sink.send(TgMsg::Close(None)).await;
    });
    tokio::spawn(async move {
        while let Some(Ok(m)) = stream.next().await {
            let f = match m {
                TgMsg::Text(t) => Frame::Text(t),
                TgMsg::Binary(b) => Frame::Binary(b),
                TgMsg::Close(_) => break,
                _ => continue,
            };
            if in_tx.send(f).is_err() {
                break;
            }
        }
    });
    Channel { tx: out_tx, rx: in_rx }
}

/// Canal de dados do WebRTC (aberto ou prestes a abrir).
pub fn from_data_channel(dc: Arc<RTCDataChannel>) -> Channel {
    let (in_tx, in_rx) = unbounded_channel();
    let (out_tx, mut out_rx) = unbounded_channel::<Frame>();
    let slot = Arc::new(Mutex::new(Some(in_tx)));

    let on_msg = slot.clone();
    dc.on_message(Box::new(move |m: DataChannelMessage| {
        let f = if m.is_string {
            Frame::Text(String::from_utf8_lossy(&m.data).into_owned())
        } else {
            Frame::Binary(m.data.to_vec())
        };
        if let Some(tx) = on_msg.lock().unwrap_or_else(|p| p.into_inner()).as_ref() {
            let _ = tx.send(f);
        }
        Box::pin(async {})
    }));
    // Fechar o canal encerra a fila de entrada, o que termina a sessão.
    dc.on_close(Box::new(move || {
        slot.lock().unwrap_or_else(|p| p.into_inner()).take();
        Box::pin(async {})
    }));

    let writer = dc.clone();
    tokio::spawn(async move {
        while let Some(f) = out_rx.recv().await {
            let r = match f {
                Frame::Text(t) => writer.send_text(t).await.map(|_| ()),
                Frame::Binary(b) => writer.send(&bytes::Bytes::from(b)).await.map(|_| ()),
            };
            if r.is_err() {
                break;
            }
        }
        let _ = writer.close().await;
    });
    Channel { tx: out_tx, rx: in_rx }
}
