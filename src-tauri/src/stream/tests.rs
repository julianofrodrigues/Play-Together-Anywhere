use std::time::Duration;

use super::*;
use crate::gamepad::MockBackend;
use crate::transport::{memory_pair, Channel};

fn peer(nick: &str, key_byte: char) -> PeerId {
    PeerId { nick: nick.into(), tag: "4821".into(), public_key: key_byte.to_string().repeat(64) }
}

fn service() -> Arc<StreamService> {
    let svc = StreamService::new(Arc::new(Hub::new(Arc::new(MockBackend::default()))), None);
    svc.offline_mode();
    svc
}

fn next_msg(ch: &mut Channel) -> Msg {
    let rt = tokio::runtime::Builder::new_current_thread().enable_time().build().unwrap();
    rt.block_on(async {
        loop {
            match tokio::time::timeout(Duration::from_secs(10), ch.rx.recv()).await.expect("mensagem a tempo") {
                Some(Frame::Text(t)) => return serde_json::from_str(&t).unwrap(),
                Some(Frame::Binary(_)) => continue,
                None => panic!("canal fechado"),
            }
        }
    })
}

const SDP: &str = "v=0\r\no=- 1 1 IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\n";

// ---------------------------------------------------------------------------
// Quem assiste
// ---------------------------------------------------------------------------

#[test]
fn offer_from_an_authorized_peer_can_be_watched_left_and_rejoined() {
    let svc = service();
    let (local, mut remote) = memory_pair();
    let guard = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Guest, local.tx.clone(), None);

    assert!(svc.on_message(guard.id, Msg::StreamOffer { sid: 7, sdp: SDP.into() }));
    let inc = svc.snapshot().incoming.expect("aviso de transmissão");
    assert_eq!((inc.sid, inc.peer.as_str(), inc.phase, inc.rejoin), (7, "Ana#4821", WatchPhase::Offered, false));

    let offer = svc.viewer_offer(7).unwrap();
    assert_eq!(offer.sdp, SDP);
    assert!(offer.ice_servers.is_empty(), "sem STUN no modo de teste");
    assert_eq!(svc.snapshot().incoming.unwrap().phase, WatchPhase::Watching);
    svc.viewer_answer(7, SDP).unwrap();
    assert_eq!(next_msg(&mut remote), Msg::StreamAnswer { sid: 7, sdp: SDP.into() });
    // A oferta vale para uma conexão só.
    assert!(svc.viewer_offer(7).is_err());

    // Sair por engano: a transmissão continua disponível.
    svc.viewer_leave(7, None);
    assert_eq!(next_msg(&mut remote), Msg::StreamLeave { sid: 7, reason: String::new() });
    assert_eq!(svc.snapshot().incoming.unwrap().phase, WatchPhase::Left);

    // Voltar: pede uma oferta nova, e ela chega marcada para abrir sozinha.
    svc.viewer_rejoin(7).unwrap();
    assert_eq!(next_msg(&mut remote), Msg::StreamJoin { sid: 7 });
    svc.on_message(guard.id, Msg::StreamOffer { sid: 7, sdp: SDP.into() });
    let inc = svc.snapshot().incoming.unwrap();
    assert_eq!((inc.phase, inc.rejoin, inc.offer), (WatchPhase::Offered, true, 2));
    assert_eq!(svc.viewer_offer(7).unwrap().sdp, SDP);
}

#[test]
fn invalid_offers_and_unknown_sessions_are_refused() {
    let svc = service();
    let (local, mut remote) = memory_pair();
    let guard = svc.register(peer("Ana", 'a'), LinkKind::Internet, Role::Host, local.tx.clone(), None);

    // Sessão que não existe (par não autorizado): ignorada.
    svc.on_message(999, Msg::StreamOffer { sid: 1, sdp: SDP.into() });
    assert!(svc.snapshot().incoming.is_none());

    // SDP fora do formato ou grande demais.
    svc.on_message(guard.id, Msg::StreamOffer { sid: 2, sdp: "oi".into() });
    assert!(svc.snapshot().incoming.is_none());
    assert!(matches!(next_msg(&mut remote), Msg::StreamLeave { sid: 2, .. }));
    // SDP acima de 64 KB: reconhecida como oferta, mas recusada.
    let huge = format!("{SDP}{}", "a".repeat(MAX_SDP));
    assert!(svc.on_text(guard.id, &serde_json::to_string(&Msg::StreamOffer { sid: 3, sdp: huge }).unwrap()));
    assert!(svc.snapshot().incoming.is_none());
    assert!(matches!(next_msg(&mut remote), Msg::StreamLeave { sid: 3, .. }));
    // Texto muito maior que isso nem chega a ser lido.
    let giant = format!("{SDP}{}", "a".repeat(MAX_SDP * 2));
    assert!(!svc.on_text(guard.id, &serde_json::to_string(&Msg::StreamOffer { sid: 4, sdp: giant }).unwrap()));
    assert!(svc.snapshot().incoming.is_none());

    // Texto que não é de transmissão segue para o resto da sessão.
    assert!(!svc.on_text(guard.id, r#"{"type":"slot","slot":2}"#));
    assert!(svc.viewer_offer(42).is_err());
    assert!(svc.viewer_answer(42, SDP).is_err());
    assert!(svc.viewer_rejoin(42).is_err());
}

#[test]
fn a_second_streamer_is_told_we_are_busy_unless_we_left() {
    let svc = service();
    let (a, _ra) = memory_pair();
    let (b, mut rb) = memory_pair();
    let ga = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Host, a.tx.clone(), None);
    let gb = svc.register(peer("Beto", 'b'), LinkKind::Lan, Role::Host, b.tx.clone(), None);
    svc.on_message(ga.id, Msg::StreamOffer { sid: 1, sdp: SDP.into() });
    svc.on_message(gb.id, Msg::StreamOffer { sid: 5, sdp: SDP.into() });
    assert_eq!(svc.snapshot().incoming.unwrap().peer, "Ana#4821");
    assert!(matches!(next_msg(&mut rb), Msg::StreamLeave { sid: 5, .. }));

    // Depois de sair da transmissão da Ana, a do Beto pode entrar.
    svc.viewer_leave(1, None);
    svc.on_message(gb.id, Msg::StreamOffer { sid: 5, sdp: SDP.into() });
    assert_eq!(svc.snapshot().incoming.unwrap().peer, "Beto#4821");
}

#[test]
fn streamer_stop_closes_the_player_and_session_end_clears_everything() {
    let svc = service();
    let (a, _ra) = memory_pair();
    let guard = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Guest, a.tx.clone(), None);
    svc.on_message(guard.id, Msg::StreamOffer { sid: 3, sdp: SDP.into() });
    // Um stop com outro sid não fecha nada.
    svc.on_message(guard.id, Msg::StreamStop { sid: 4, reason: String::new() });
    assert!(svc.snapshot().incoming.is_some());
    svc.on_message(guard.id, Msg::StreamStop { sid: 3, reason: String::new() });
    let snap = svc.snapshot();
    assert!(snap.incoming.is_none());
    assert_eq!(snap.notice.as_deref(), Some("Ana#4821 encerrou a transmissão."));

    svc.on_message(guard.id, Msg::StreamOffer { sid: 8, sdp: SDP.into() });
    drop(guard);
    let snap = svc.snapshot();
    assert!(snap.links.is_empty() && snap.incoming.is_none());
}

/// (v0.4.3) A conexão com quem transmite cai e volta (LAN instável): se o amigo ainda
/// transmite a mesma sessão, o player reabre sozinho, sem "Assistir" nem parar e transmitir de novo.
#[test]
fn watching_resumes_by_itself_after_the_link_drops_and_returns() {
    let svc = service();
    let (a, _ra) = memory_pair();
    let guard = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Guest, a.tx.clone(), None);
    svc.on_message(guard.id, Msg::StreamOffer { sid: 7, sdp: SDP.into() });
    svc.viewer_offer(7).unwrap(); // assistindo

    drop(guard); // a sessão caiu
    let snap = svc.snapshot();
    assert!(snap.incoming.is_none());
    assert!(snap.notice.unwrap().contains("volta sozinha"));

    // O mesmo amigo reconecta e a mesma transmissão chega de novo: abre sozinha.
    let (b, _rb) = memory_pair();
    let guard = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Guest, b.tx.clone(), None);
    svc.on_message(guard.id, Msg::StreamOffer { sid: 7, sdp: SDP.into() });
    assert!(svc.snapshot().incoming.unwrap().rejoin, "player abre sozinho");

    // Outro amigo, ou outra transmissão, não herda a retomada.
    drop(guard);
    let (c, _rc) = memory_pair();
    let guard = svc.register(peer("Beto", 'b'), LinkKind::Lan, Role::Guest, c.tx.clone(), None);
    svc.on_message(guard.id, Msg::StreamOffer { sid: 7, sdp: SDP.into() });
    assert!(!svc.snapshot().incoming.unwrap().rejoin);
}

/// (v0.5.8) Reconexão rápida: a sessão nova do mesmo amigo entra (e manda a oferta) antes de a
/// antiga terminar. Antes, a oferta era recusada como se fosse "outro amigo transmitindo".
#[test]
fn an_offer_on_the_new_session_of_the_same_friend_takes_over() {
    let svc = service();
    let (a, _ra) = memory_pair();
    let old = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Guest, a.tx.clone(), None);
    svc.on_message(old.id, Msg::StreamOffer { sid: 7, sdp: SDP.into() });
    svc.viewer_offer(7).unwrap(); // assistindo

    let (b, mut rb) = memory_pair();
    let new = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Guest, b.tx.clone(), None);
    svc.on_message(new.id, Msg::StreamOffer { sid: 7, sdp: SDP.into() });
    let inc = svc.snapshot().incoming.expect("a oferta nova foi aceita");
    assert_eq!((inc.link_id, inc.rejoin), (new.id, true), "sessão nova, player reabre sozinho");

    // A sessão antiga termina depois: não apaga a transmissão que já está na nova.
    drop(old);
    assert_eq!(svc.snapshot().incoming.unwrap().link_id, new.id);
    assert!(rb.rx.try_recv().is_err(), "nada de StreamLeave para a sessão nova");

    // Outro amigo continua sendo recusado enquanto assistimos.
    let (c, mut rc) = memory_pair();
    let beto = svc.register(peer("Beto", 'b'), LinkKind::Lan, Role::Guest, c.tx.clone(), None);
    svc.viewer_offer(7).unwrap();
    svc.on_message(beto.id, Msg::StreamOffer { sid: 9, sdp: SDP.into() });
    assert!(matches!(next_msg(&mut rc), Msg::StreamLeave { sid: 9, .. }));
}

/// (v0.5.3) Perfil do Remote Play: quem assiste pode baixar a taxa de vídeo (vale para todos,
/// porque o codificador é um só), nunca subir acima da rota. O limite some quando ele sai.
#[test]
fn viewer_bitrate_caps_lower_the_shared_rate_and_go_away_when_they_leave() {
    assert_eq!(effective_bitrate(20_000_000, []), 20_000_000);
    assert_eq!(effective_bitrate(20_000_000, [10_000_000, 4_000_000]), 4_000_000, "o menor pedido vale");
    assert_eq!(effective_bitrate(8_000_000, [30_000_000]), 8_000_000, "não sobe acima da taxa da rota");
    assert_eq!(effective_bitrate(20_000_000, [1]), MIN_VIEWER_BITRATE, "pedido absurdo é limitado");

    let svc = service();
    let media = MediaPipeline::new(SendParams::for_route(LinkKind::Lan));
    let base = media.video_bitrate();
    {
        let mut st = svc.lock();
        let viewers = BTreeMap::from([(1, Viewer::invited(1)), (2, Viewer::invited(2))]);
        st.broadcast = Some(Broadcast {
            sid: 9,
            source: "Tela inteira".into(),
            base_bitrate: base,
            media: media.clone(),
            viewers,
            phase: SendPhase::Live,
            encoder: None,
            warning: None,
            next_gen: 3,
            away: BTreeSet::new(),
            device: false,
            profile: RouteProfile::Auto,
            audio: "Som do PC inteiro".into(),
            audio_note: None,
        });
    }
    svc.set_viewer_cap(9, 1, 1, Some(4_000_000));
    assert_eq!(media.video_bitrate(), 4_000_000);
    // Conexão antiga (outra geração) ou outra transmissão: ignorado.
    svc.set_viewer_cap(9, 2, 99, Some(1_000_000));
    svc.set_viewer_cap(8, 2, 2, Some(1_000_000));
    assert_eq!(media.video_bitrate(), 4_000_000);
    // Mudança rápida demais do mesmo amigo: ignorada (o celular reenvia o pedido depois).
    svc.set_viewer_cap(9, 1, 1, None);
    assert_eq!(media.video_bitrate(), 4_000_000);
    // Outro amigo pede menos: vale para todos. Quando ele sai, volta ao limite do primeiro.
    svc.set_viewer_cap(9, 2, 2, Some(2_000_000));
    assert_eq!(media.video_bitrate(), 2_000_000);
    svc.set_viewer(9, 2, 2, ViewerPhase::Left, None);
    assert_eq!(media.video_bitrate(), 4_000_000);
    // Passado o intervalo, o primeiro tira o limite: volta à taxa da rota.
    std::thread::sleep(VIEWER_BITRATE_INTERVAL + Duration::from_millis(50));
    svc.set_viewer_cap(9, 1, 1, None);
    assert_eq!(media.video_bitrate(), base);
}

/// (v0.5.4) Taxa automática (perda na rede de um amigo) e largura pedida pela tela dele: o menor
/// valor vale para todos, nunca acima da rota, e some quando ele sai.
#[test]
fn automatic_caps_and_requested_widths_are_shared_and_go_away_when_viewers_leave() {
    let svc = service();
    let lan = SendParams::for_route(LinkKind::Lan);
    let media = MediaPipeline::new(lan);
    {
        let mut st = svc.lock();
        let viewers = BTreeMap::from([(1, Viewer::invited(1)), (2, Viewer::invited(2))]);
        st.broadcast = Some(Broadcast {
            sid: 9,
            source: "Tela inteira".into(),
            base_bitrate: media.video_bitrate(),
            media: media.clone(),
            viewers,
            phase: SendPhase::Live,
            encoder: None,
            warning: None,
            next_gen: 3,
            away: BTreeSet::new(),
            device: false,
            profile: RouteProfile::Auto,
            audio: "Som do PC inteiro".into(),
            audio_note: None,
        });
    }
    // O Wi-Fi do tablet perde pacotes: a taxa de todos cai para o limite automático dele.
    svc.set_viewer_auto_cap(9, 1, 1, Some(6_000_000));
    assert_eq!(media.video_bitrate(), 6_000_000);
    // (O painel mostra este valor como `autoBitrate`; aqui não há links, então confere o estado.)
    assert_eq!(svc.lock().broadcast.as_ref().unwrap().viewers[&1].auto_cap, Some(6_000_000));
    // Geração antiga é ignorada; valor absurdo é limitado ao mínimo.
    svc.set_viewer_auto_cap(9, 2, 99, Some(1));
    assert_eq!(media.video_bitrate(), 6_000_000);
    svc.set_viewer_auto_cap(9, 2, 2, Some(1));
    assert_eq!(media.video_bitrate(), MIN_VIEWER_BITRATE);
    svc.set_viewer_auto_cap(9, 2, 2, None);
    assert_eq!(media.video_bitrate(), 6_000_000, "a rede do segundo melhorou");

    // A tela do celular pede 1280 px; um pedido acima da rota não sobe nada.
    svc.set_viewer_width(9, 2, 2, Some(1280));
    assert_eq!(media.max_width(), 1280);
    svc.set_viewer_width(9, 1, 1, Some(99_999));
    assert_eq!(media.max_width(), 1280, "vale o menor");
    // Quem saiu não limita mais nada.
    svc.set_viewer(9, 2, 2, ViewerPhase::Left, None);
    assert_eq!(media.max_width(), lan.max_width);
    svc.set_viewer(9, 1, 1, ViewerPhase::Left, None);
    assert_eq!(media.video_bitrate(), lan.video_bitrate);
}

#[test]
fn dismiss_only_removes_a_stream_we_already_left() {
    let svc = service();
    let (a, _ra) = memory_pair();
    let guard = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Guest, a.tx.clone(), None);
    svc.on_message(guard.id, Msg::StreamOffer { sid: 3, sdp: SDP.into() });
    svc.viewer_dismiss(3);
    assert!(svc.snapshot().incoming.is_some());
    svc.viewer_leave(3, Some("recusou".into()));
    svc.viewer_dismiss(3);
    assert!(svc.snapshot().incoming.is_none());
}

// ---------------------------------------------------------------------------
// Quem transmite (sem captura: só as regras)
// ---------------------------------------------------------------------------

#[test]
fn start_needs_friends_and_join_is_refused_without_a_broadcast() {
    let svc = service();
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    assert!(rt.block_on(svc.start(CaptureSource::Monitor, vec![])).is_err());
    assert!(rt.block_on(svc.start(CaptureSource::Monitor, vec![42])).is_err());
    assert!(rt.block_on(svc.invite(1)).is_err());
    assert!(svc.snapshot().outgoing.is_none());

    // Pedido para voltar a uma transmissão que não existe: o amigo é avisado.
    let (a, mut ra) = memory_pair();
    let guard = svc.register(peer("Ana", 'a'), LinkKind::Lan, Role::Host, a.tx.clone(), None);
    svc.on_message(guard.id, Msg::StreamJoin { sid: 9 });
    assert!(matches!(next_msg(&mut ra), Msg::StreamStop { sid: 9, .. }));
}

/// Ponta a ponta no mesmo PC, com **dois** amigos assistindo a mesma
/// transmissão: captura real (tela inteira, DXGI), H.264 pela GPU (ou
/// software), áudio WASAPI + Opus e WebRTC até dois receptores webrtc-rs. Cada
/// um devolve uma manete pelo canal "input" e ocupa o próprio slot.
///
/// Precisa de uma sessão de desktop com monitor (não roda em CI sem tela):
/// `cargo test stream::tests::end_to_end -- --ignored --nocapture`
#[cfg(windows)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
#[ignore]
async fn end_to_end_two_viewers_watch_the_same_stream() {
    use std::sync::atomic::{AtomicUsize, Ordering};
    use webrtc::api::interceptor_registry::register_default_interceptors;
    use webrtc::api::media_engine::MediaEngine;
    use webrtc::api::APIBuilder;
    use webrtc::data_channel::RTCDataChannel;
    use webrtc::interceptor::registry::Registry;
    use webrtc::peer_connection::configuration::RTCConfiguration;
    use webrtc::peer_connection::sdp::session_description::RTCSessionDescription;
    use webrtc::peer_connection::RTCPeerConnection;
    use webrtc::rtp_transceiver::rtp_receiver::RTCRtpReceiver;
    use webrtc::track::track_remote::TrackRemote;

    use crate::protocol::{buttons, InputPacket, PadState};

    struct Receiver {
        pc: Arc<RTCPeerConnection>,
        video: Arc<AtomicUsize>,
        audio: Arc<AtomicUsize>,
        dc: Arc<RTCDataChannel>,
    }

    async fn receiver(offer: &str, conn: &ViewerConn) -> Receiver {
        let mut media = MediaEngine::default();
        media.register_default_codecs().unwrap();
        let reg = register_default_interceptors(Registry::new(), &mut media).unwrap();
        let api = APIBuilder::new().with_media_engine(media).with_interceptor_registry(reg).build();
        let pc = Arc::new(api.new_peer_connection(RTCConfiguration::default()).await.unwrap());
        let (video, audio) = (Arc::new(AtomicUsize::new(0)), Arc::new(AtomicUsize::new(0)));
        let (vb, ap) = (video.clone(), audio.clone());
        pc.on_track(Box::new(move |track: Arc<TrackRemote>, _: Arc<RTCRtpReceiver>, _| {
            let (vb, ap) = (vb.clone(), ap.clone());
            tokio::spawn(async move {
                let is_video = track.codec().capability.mime_type.to_lowercase().contains("h264");
                while let Ok((pkt, _)) = track.read_rtp().await {
                    if is_video {
                        vb.fetch_add(pkt.payload.len(), Ordering::Relaxed);
                    } else {
                        ap.fetch_add(1, Ordering::Relaxed);
                    }
                }
            });
            Box::pin(async {})
        }));
        let (dc_tx, mut dc_rx) = tokio::sync::mpsc::unbounded_channel::<Arc<RTCDataChannel>>();
        pc.on_data_channel(Box::new(move |dc: Arc<RTCDataChannel>| {
            let tx = dc_tx.clone();
            let d = dc.clone();
            dc.on_open(Box::new(move || {
                let _ = tx.send(d.clone());
                Box::pin(async {})
            }));
            Box::pin(async {})
        }));
        pc.set_remote_description(RTCSessionDescription::offer(offer.to_owned()).unwrap()).await.unwrap();
        let answer = pc.create_answer(None).await.unwrap();
        let mut done = pc.gathering_complete_promise().await;
        pc.set_local_description(answer).await.unwrap();
        let _ = done.recv().await;
        conn.accept_answer(&pc.local_description().await.unwrap().sdp).await.unwrap();
        let dc = tokio::time::timeout(Duration::from_secs(15), dc_rx.recv()).await.expect("canal input abriu").unwrap();
        assert_eq!(dc.label(), sender::INPUT_LABEL);
        Receiver { pc, video, audio, dc }
    }

    let backend = Arc::new(MockBackend::default());
    let hub = Arc::new(Hub::new(backend.clone()));
    let cfg = NetConfig { stun_servers: vec![], turn_servers: vec![] };
    let media = MediaPipeline::new(SendParams::for_route(LinkKind::Lan));
    let updates = Arc::new(Mutex::new(Vec::<MediaUpdate>::new()));
    let log = updates.clone();
    let m = media.clone();
    let rt = tokio::runtime::Handle::current();
    tokio::task::spawn_blocking(move || m.start(CaptureSource::Monitor, rt, Arc::new(move |u| log.lock().unwrap().push(u))))
        .await
        .unwrap()
        .expect("captura abriu");

    let ana = ViewerConn::new(&cfg, &media, InputRouter::new(hub.clone(), "Ana#4821", &"a".repeat(64), LinkKind::Lan, None), Arc::new(|_| {}))
        .await
        .unwrap();
    let beto = ViewerConn::new(&cfg, &media, InputRouter::new(hub.clone(), "Beto#1111", &"b".repeat(64), LinkKind::Lan, None), Arc::new(|_| {}))
        .await
        .unwrap();
    assert!(ana.offer.contains("H264") && ana.offer.contains("opus"), "{}", ana.offer);
    let ra = receiver(&ana.offer.clone(), &ana).await;
    let rb = receiver(&beto.offer.clone(), &beto).await;

    let msg = |b: u16| {
        let mut v = vec![0u8];
        v.extend_from_slice(&InputPacket { flags: 1, state: PadState { buttons: b, ..Default::default() }, seq: 1 }.encode());
        bytes::Bytes::from(v)
    };
    let enough = |r: &Receiver| r.video.load(Ordering::Relaxed) > 10_000 && r.audio.load(Ordering::Relaxed) > 20;
    let live = || updates.lock().unwrap().iter().any(|u| matches!(u, MediaUpdate::Live { .. }));
    let started = tokio::time::Instant::now();
    let deadline = started + Duration::from_secs(25);
    while tokio::time::Instant::now() < deadline {
        let _ = ra.dc.send(&msg(buttons::A)).await;
        let _ = rb.dc.send(&msg(buttons::B)).await;
        // Espera tudo: o aviso "ao vivo", imagem e som nos dois e as duas manetes.
        if live() && enough(&ra) && enough(&rb) && backend.handles().len() >= 2 {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    println!("tudo chegou em {:?}", started.elapsed());
    let log = updates.lock().unwrap().clone();
    println!("eventos da captura: {log:?}");
    for (name, r) in [("Ana", &ra), ("Beto", &rb)] {
        println!("{name}: vídeo {} bytes, áudio {} pacotes", r.video.load(Ordering::Relaxed), r.audio.load(Ordering::Relaxed));
    }
    assert!(!log.iter().any(|u| matches!(u, MediaUpdate::Failed(_))), "{log:?}");
    assert!(log.iter().any(|u| matches!(u, MediaUpdate::Live { .. })), "{log:?}");
    assert!(enough(&ra), "vídeo/áudio não chegou para a Ana");
    assert!(enough(&rb), "vídeo/áudio não chegou para o Beto");
    let mut pressed: Vec<u16> = backend.handles().iter().map(|h| h.state().buttons).collect();
    pressed.sort_unstable();
    assert_eq!(pressed, [buttons::A, buttons::B], "cada amigo controla o próprio slot");

    // A Ana sai; o Beto continua recebendo.
    ana.stop().await;
    let _ = ra.pc.close().await;
    let before = rb.video.load(Ordering::Relaxed);
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert!(rb.video.load(Ordering::Relaxed) > before, "o Beto parou de receber quando a Ana saiu");
    assert_eq!(hub.snapshot().slots.iter().filter(|s| s.device.is_some()).count(), 1);

    beto.stop().await;
    media.stop();
    let _ = rb.pc.close().await;
    assert!(hub.snapshot().slots.iter().all(|s| s.device.is_none()));
}

// ---------------------------------------------------------------------------
// (v0.5.5) Mouse do PC tocando a tela do celular e perfil LAN/Internet
// ---------------------------------------------------------------------------

/// Monta uma transmissão com um amigo `Watching` (link 1, geração 1) e um executor que guarda
/// os toques recebidos. `device` escolhe se a fonte é a tela do celular.
fn touch_setup(device: bool) -> (Arc<StreamService>, Arc<std::sync::Mutex<Vec<touch::TouchCmd>>>, Arc<MediaPipeline>) {
    let svc = service();
    let media = MediaPipeline::new(SendParams::for_route(LinkKind::Lan));
    {
        let mut st = svc.lock();
        let mut v = Viewer::invited(1);
        v.phase = ViewerPhase::Watching;
        st.broadcast = Some(Broadcast {
            sid: 9,
            source: "Tela do celular".into(),
            base_bitrate: media.video_bitrate(),
            media: media.clone(),
            viewers: BTreeMap::from([(1, v)]),
            phase: SendPhase::Live,
            encoder: None,
            warning: None,
            next_gen: 2,
            away: BTreeSet::new(),
            device,
            profile: RouteProfile::Auto,
            audio: "Som do PC inteiro".into(),
            audio_note: None,
        });
    }
    let got: Arc<std::sync::Mutex<Vec<touch::TouchCmd>>> = Default::default();
    let log = got.clone();
    svc.set_touch_sink(Arc::new(move |c| log.lock().unwrap().extend_from_slice(c)));
    (svc, got, media)
}

fn pointer(action: touch::PointerAction, x: f32, y: f32) -> touch::PointerEvent {
    touch::PointerEvent { id: 0, action, x, y, pressure: 1.0, dx: 0.0, dy: 0.0 }
}

#[test]
fn the_mouse_only_touches_the_screen_when_the_owner_allows_it() {
    use touch::{PointerAction as A, TouchAction};
    let (svc, got, _m) = touch_setup(true);
    // Desligado por padrão: o evento é ignorado.
    svc.on_pointer(9, 1, 1, pointer(A::Down, 0.5, 0.5));
    assert!(got.lock().unwrap().is_empty());
    assert!(!svc.snapshot().outgoing.unwrap().touch_control);

    svc.set_touch_control(true).unwrap();
    assert!(svc.snapshot().outgoing.unwrap().touch_control);
    svc.on_pointer(9, 1, 1, pointer(A::Down, 0.25, 0.75));
    assert_eq!(got.lock().unwrap().len(), 1);
    assert_eq!(got.lock().unwrap()[0].action, TouchAction::Down);

    // Outra transmissão, geração antiga de conexão e amigo desconhecido: nada passa.
    let before = got.lock().unwrap().len();
    svc.on_pointer(8, 1, 1, pointer(A::Move, 0.3, 0.3));
    svc.on_pointer(9, 1, 7, pointer(A::Move, 0.3, 0.3));
    svc.on_pointer(9, 2, 1, pointer(A::Down, 0.3, 0.3));
    assert_eq!(got.lock().unwrap().len(), before);

    // Revogar a permissão solta o dedo que estava na tela e bloqueia o resto.
    svc.set_touch_control(false).unwrap();
    assert_eq!(got.lock().unwrap().last().map(|c| c.action), Some(TouchAction::Cancel));
    let after = got.lock().unwrap().len();
    svc.on_pointer(9, 1, 1, pointer(A::Down, 0.5, 0.5));
    assert_eq!(got.lock().unwrap().len(), after);
}

#[test]
fn the_mouse_never_touches_a_pc_window_broadcast_and_leaving_releases_the_finger() {
    use touch::{PointerAction as A, TouchAction};
    // Fonte que não é a tela do celular: não há o que tocar, e a permissão nem pode ser ligada.
    let (svc, got, _m) = touch_setup(false);
    assert!(svc.set_touch_control(true).is_err());
    svc.on_pointer(9, 1, 1, pointer(A::Down, 0.5, 0.5));
    assert!(got.lock().unwrap().is_empty());

    // Tela do celular: o amigo que sai (ou perde a conexão) com o dedo na tela o solta.
    let (svc, got, _m) = touch_setup(true);
    svc.set_touch_control(true).unwrap();
    svc.on_pointer(9, 1, 1, pointer(A::Down, 0.5, 0.5));
    svc.on_viewer_event(9, 1, 1, ViewerEvent::Closed);
    assert_eq!(got.lock().unwrap().last().map(|c| c.action), Some(TouchAction::Cancel));
    // Quem saiu não toca mais.
    let n = got.lock().unwrap().len();
    svc.on_pointer(9, 1, 1, pointer(A::Down, 0.5, 0.5));
    assert_eq!(got.lock().unwrap().len(), n);
}

#[test]
fn ending_the_broadcast_releases_the_fingers_and_resets_the_permission() {
    use touch::{PointerAction as A, TouchAction};
    let (svc, got, _m) = touch_setup(true);
    svc.set_touch_control(true).unwrap();
    svc.on_pointer(9, 1, 1, pointer(A::Down, 0.5, 0.5));
    svc.end_broadcast(9, None);
    assert_eq!(got.lock().unwrap().last().map(|c| c.action), Some(TouchAction::Cancel));
    assert!(!svc.lock().touch_control, "a próxima transmissão começa sem o mouse liberado");
}

#[test]
fn pointer_events_arrive_through_the_viewer_event_path() {
    use touch::PointerAction as A;
    let (svc, got, _m) = touch_setup(true);
    svc.set_touch_control(true).unwrap();
    svc.on_viewer_event(9, 1, 1, ViewerEvent::Pointer(pointer(A::Down, 0.1, 0.9)));
    assert_eq!(got.lock().unwrap().len(), 1);
}

#[test]
fn the_profile_switches_the_video_rate_between_lan_and_internet() {
    let (svc, _got, media) = touch_setup(true);
    let lan = SendParams::for_route(LinkKind::Lan).video_bitrate;
    let net = SendParams::for_route(LinkKind::Internet).video_bitrate;
    assert_eq!(media.video_bitrate(), lan);
    svc.set_profile(RouteProfile::Internet).unwrap();
    assert_eq!(media.video_bitrate(), net);
    assert_eq!(svc.snapshot().outgoing.unwrap().profile, RouteProfile::Internet);
    svc.set_profile(RouteProfile::Lan).unwrap();
    assert_eq!(media.video_bitrate(), lan);
    svc.set_profile(RouteProfile::Auto).unwrap();
    assert_eq!(media.video_bitrate(), lan, "automático volta à taxa da rota");
    // Um limite de quem assiste continua valendo por cima do perfil.
    svc.set_viewer_cap(9, 1, 1, Some(3_000_000));
    svc.set_profile(RouteProfile::Lan).unwrap();
    assert_eq!(media.video_bitrate(), 3_000_000);
    // Sem transmissão não há o que escolher.
    assert!(service().set_profile(RouteProfile::Lan).is_err());
}

#[test]
fn a_device_broadcast_is_allowed_to_start_only_on_phones_and_tests() {
    assert!(StreamService::snapshot_locked(&SState::default()).can_send);
    assert_eq!(source_label(CaptureSource::Device).unwrap(), "Tela do celular");
}