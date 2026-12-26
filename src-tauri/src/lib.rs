mod auth;
mod controllers;
mod crashlog;
mod discovery;
mod friend;
mod gamepad;
mod identity;
mod invite;
mod native_pad;
mod pad_link;
mod pad_touch;
mod peers;
mod protocol;
mod rtc;
mod server;
mod stream;
mod transport;
mod trust;
mod tv;

use std::sync::Arc;

use controllers::Hub;
use discovery::{DiscoveryResponder, DISCOVERY_PORT};
use friend::FriendClient;
use identity::{IdentityService, OsVault};
use peers::PeerService;
use server::LocalServer;
use stream::StreamService;
use tauri::{Emitter, Manager};
use trust::TrustStore;

/// Evento enviado ao frontend sempre que os slots ou o pareamento mudam.
pub const CONTROLLERS_EVENT: &str = "controllers-changed";
/// Convites, solicitações pendentes e amigos confiáveis (lado do host).
pub const PEERS_EVENT: &str = "peers-changed";
/// Estado da conexão com a sala de um amigo (lado do cliente).
pub const FRIEND_EVENT: &str = "friend-status";
/// Transmissão de tela: pares conectados, transmissão enviada e recebida (v0.4.0).
pub const STREAM_EVENT: &str = "stream-changed";
/// (v0.5.6) Modo controle direto pelo QR Code do PC (`pad_link.rs`).
pub const PAD_LINK_EVENT: &str = "pad-link-status";

/// (v0.5.2) A manete física lida pelo código nativo (Android InputManager / iOS GameController)
/// vai direto para a sala do amigo, sem passar pela WebView. Com a WebView pausada (tela apagando,
/// app em segundo plano) a entrada e o heartbeat da sessão continuam.
///
/// (v0.5.3) Durante o Remote Play, o mesmo pacote também vai para a interface (evento
/// `native-pad-input`), que o envia pelo canal "input" da transmissão. Veja `native_pad.rs`.
#[cfg(mobile)]
fn connect_native_pad(app: tauri::AppHandle, friend: Arc<FriendClient>, pad_link: Arc<pad_link::PadLink>) {
    use std::sync::atomic::{AtomicU16, Ordering};
    let seq = AtomicU16::new(0);
    tauri_plugin_pta_controller::set_input_sink(move |p| {
        let raw = native_pad::RawPad {
            connected: p.connected,
            buttons: p.buttons,
            lt: p.lt,
            rt: p.rt,
            lx: p.lx,
            ly: p.ly,
            rx: p.rx,
            ry: p.ry,
        };
        let packet = native_pad::to_packet(&raw, seq.fetch_add(1, Ordering::Relaxed));
        if native_pad::forward_enabled() {
            let forwarded = native_pad::ForwardedPad { connected: raw.connected, packet: packet.to_vec() };
            let _ = app.emit(native_pad::NATIVE_PAD_EVENT, forwarded);
        }
        let _ = friend.send_native_input(raw.connected, packet.to_vec());
        // (v0.5.6) Modo controle direto (QR Code do PC): sem sessão ativa, não faz nada.
        pad_link.send_native_input(raw.connected, packet.to_vec());
    });
}

/// (v0.5.5) Executor de toques do celular: converte os toques validados do app para o plugin
/// nativo (Android: `TouchInjectorService`). Serve ao mouse do PC e aos controles do Hub.
#[cfg(mobile)]
fn mobile_touch_sink() -> stream::TouchSink {
    use stream::touch::TouchAction;
    use tauri_plugin_pta_controller::{inject_touch, TouchPoint};
    Arc::new(|cmds| {
        let points = cmds
            .iter()
            .map(|c| TouchPoint {
                id: c.id,
                action: match c.action {
                    TouchAction::Down => 0,
                    TouchAction::Move => 1,
                    TouchAction::Up => 2,
                    TouchAction::Cancel => 3,
                },
                x: c.x,
                y: c.y,
                pressure: c.pressure,
            })
            .collect();
        inject_touch(points);
    })
}

/// (v0.5.5) Liga a captura nativa de tela e áudio do celular às trilhas WebRTC (`stream/ingest.rs`).
#[cfg(mobile)]
fn connect_media_sink() {
    use stream::ingest;
    use tauri_plugin_pta_controller::{set_media_sink, MediaSink};
    set_media_sink(MediaSink {
        video: Arc::new(|data, pts_us, key| {
            ingest::video(data, pts_us, key);
        }),
        audio: Arc::new(|pcm| {
            ingest::audio_pcm(pcm);
        }),
        info: Arc::new(ingest::info),
        failed: Arc::new(ingest::failed),
        control: Arc::new(|| ingest::pack_control(ingest::control())),
    });
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let hub = Arc::new(Hub::new(gamepad::default_backend()));
    let identity = Arc::new(IdentityService::new(Box::new(OsVault)));

    let builder = tauri::Builder::default();
    // (v0.5.1) Celular: Deep Links (convite aberto direto no app) e câmera para ler o QR Code.
    // No Desktop nada muda: os plugins nem são compilados.
    // (v0.5.2) Também no celular: manete física nativa, Foreground Service com tela bloqueada,
    // Modo Economia OLED (pta-controller) e resposta tátil do controle virtual (haptics).
    #[cfg(mobile)]
    let builder = builder
        .plugin(tauri_plugin_deep_link::init())
        .plugin(tauri_plugin_barcode_scanner::init())
        .plugin(tauri_plugin_haptics::init())
        .plugin(tauri_plugin_pta_controller::init());

    builder
        .manage(identity.clone())
        .manage(hub.clone())
        .setup(move |app| {
            let handle = app.handle().clone();
            hub.set_listener(move |snapshot| {
                let _ = handle.emit(CONTROLLERS_EVENT, snapshot);
            });

            // Pares confiáveis e configuração opcional de rede (TURN) ficam na pasta de dados do app.
            let dir = app.path().app_data_dir()?;
            // (v0.4.3) Registro de falhas: panics, falhas nativas e fechamento inesperado (veja crashlog.rs).
            crashlog::install(dir.join("logs"));
            let trust = Arc::new(TrustStore::open(dir.join("trust.json")));
            let net_path = dir.join("network.json");

            let stream = StreamService::new(hub.clone(), Some(net_path.clone()));
            let handle = app.handle().clone();
            stream.set_listener(move |snapshot| {
                let _ = handle.emit(STREAM_EVENT, snapshot);
            });

            let peers = PeerService::new(identity.clone(), hub.clone(), trust.clone(), Some(net_path.clone()));
            peers.set_stream(stream.clone());
            let handle = app.handle().clone();
            peers.set_listener(move |snapshot| {
                let _ = handle.emit(PEERS_EVENT, snapshot);
            });

            // (v0.6.0) TVs na mesma rede: página /tv, aprovação com código e a TV como destino.
            let tv = tv::TvService::new(stream.clone());
            let handle = app.handle().clone();
            tv.set_listener(move |snapshot| {
                let _ = handle.emit(tv::TV_EVENT, snapshot);
            });
            let server = LocalServer::start_with_tv(hub.clone(), peers.clone(), Some(tv.clone()));
            app.manage(tv);
            // Se a porta de descoberta estiver ocupada (outra cópia do app), a LAN Direta
            // por broadcast fica indisponível, mas a conexão pela Internet continua.
            if let Err(e) = DiscoveryResponder::start(DISCOVERY_PORT, peers.clone()) {
                eprintln!("descoberta na LAN indisponível: {e}");
            }

            // (v0.5.5) Hub Multi-Controles: no celular, os botões dos outros jogadores viram toques
            // e o mouse do PC pode tocar a tela transmitida. No Desktop o serviço existe, mas sem
            // executor de toques ele fica indisponível (`HubMobileStatus::available`).
            let hub_mobile = pad_touch::HubMobile::new(hub.clone(), pad_touch::load_map(&dir.join("pad-touch.json")));
            #[cfg(mobile)]
            {
                connect_media_sink();
                let sink = mobile_touch_sink();
                stream.set_touch_sink(sink.clone());
                hub_mobile.attach(sink);
                // Solta dedos esquecidos (um "levantar" perdido no canal sem retransmissão).
                let ticker = stream.clone();
                tauri::async_runtime::spawn(async move {
                    let mut tick = tokio::time::interval(std::time::Duration::from_millis(500));
                    loop {
                        tick.tick().await;
                        ticker.touch_tick();
                    }
                });
            }
            app.manage(hub_mobile);

            let friend = FriendClient::new(identity.clone(), trust, Some(net_path));
            friend.set_stream(stream.clone());
            // (v0.5.6) Modo controle direto: QR Code do PC, sem identidade nem sala de amigo.
            let pad_link = pad_link::PadLink::new();
            let handle = app.handle().clone();
            pad_link.set_listener(move |status| {
                let _ = handle.emit(PAD_LINK_EVENT, status);
            });
            #[cfg(mobile)]
            connect_native_pad(app.handle().clone(), friend.clone(), pad_link.clone());
            let handle = app.handle().clone();
            friend.set_listener(move |status| {
                let _ = handle.emit(FRIEND_EVENT, status);
            });

            app.manage(pad_link);
            app.manage(server);
            app.manage(peers);
            app.manage(friend);
            app.manage(stream);
            Ok(())
        })
        .invoke_handler(tauri::generate_handler![
            identity::get_identity,
            identity::create_identity,
            server::server_status,
            server::pairing_start,
            server::pairing_stop,
            controllers::controllers_snapshot,
            controllers::controller_disconnect,
            controllers::controller_move,
            controllers::controllers_relay,
            peers::invite_create,
            peers::invite_cancel,
            peers::invite_submit_answer,
            peers::peers_snapshot,
            peers::peer_decide,
            peers::peer_untrust,
            friend::friend_join,
            friend::friend_reconnect,
            friend::friend_leave,
            friend::friend_input,
            friend::friend_status,
            friend::friend_hosts,
            friend::friend_forget_host,
            stream::stream_snapshot,
            stream::stream_sources,
            stream::stream_start,
            stream::stream_invite,
            stream::stream_stop,
            stream::stream_viewer_offer,
            stream::stream_viewer_answer,
            stream::stream_viewer_leave,
            stream::stream_viewer_rejoin,
            stream::stream_viewer_dismiss,
            stream::stream_clear_notice,
            stream::stream_touch_control,
            stream::stream_profile,
            stream::stream_audio_apps,
            stream::touch_diag,
            tv::tv_info,
            tv::tv_decide,
            tv::tv_disconnect,
            stream::ingest::capture_endpoint,
            pad_touch::hub_mobile_status,
            pad_touch::hub_mobile_set,
            native_pad::native_pad_forward,
            native_pad::native_pad_layout,
            pad_link::pad_link_connect,
            pad_link::pad_link_leave,
            pad_link::pad_link_input,
            pad_link::pad_link_status,
        ])
        .build(tauri::generate_context!())
        .expect("erro ao montar o Play Together Anywhere")
        .run(|_app, event| {
            // Fim normal: apaga a marca de "em execução". Se ela sobrar, o app anterior caiu.
            if let tauri::RunEvent::Exit = event {
                crashlog::clean_exit();
            }
        });
}
