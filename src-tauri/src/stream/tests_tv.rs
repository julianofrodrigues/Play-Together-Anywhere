//! (v0.6.0) Testes do som por app e da TV na mesma rede (regras de segurança da TV).

use std::time::Duration;

use super::*;
use crate::gamepad::MockBackend;

const SDP: &str = "v=0\r\no=- 1 1 IN IP4 0.0.0.0\r\ns=-\r\nt=0 0\r\n";

fn service() -> Arc<StreamService> {
    let svc = StreamService::new(Arc::new(Hub::new(Arc::new(MockBackend::default()))), None);
    svc.offline_mode();
    svc
}

fn tv_link(route: TvRoute) -> (TvLink, tokio::sync::mpsc::UnboundedReceiver<Frame>) {
    let (tx, rx) = tokio::sync::mpsc::unbounded_channel();
    (TvLink { out: mse::TvOut { tx, queued: Arc::new(std::sync::atomic::AtomicUsize::new(0)) }, route }, rx)
}

fn tv_peer() -> PeerId {
    PeerId { nick: "TV LG".into(), tag: "4821".into(), public_key: format!("tv-{}", "a".repeat(48)) }
}

fn broadcast(media: Arc<MediaPipeline>, viewers: BTreeMap<u64, Viewer>, device: bool) -> Broadcast {
    Broadcast {
        sid: 9,
        source: "Jogo".into(),
        base_bitrate: media.video_bitrate(),
        media,
        viewers,
        phase: SendPhase::Live,
        encoder: None,
        warning: None,
        next_gen: 2,
        away: BTreeSet::new(),
        device,
        profile: RouteProfile::Auto,
        audio: "Só o som de Jogo.exe".into(),
        audio_note: None,
    }
}

#[test]
fn the_audio_choice_is_checked_against_the_source() {
    use audio_target::{AudioChoice, AudioPlan};
    // Celular: o som é do nativo, qualquer pedido é ignorado.
    assert_eq!(audio_plan(CaptureSource::Device, Some(AudioChoice::System)), Ok(AudioPlan::None));
    // Tela inteira: padrão é o PC inteiro; "só a janela" não existe.
    assert_eq!(audio_plan(CaptureSource::Monitor, None), Ok(AudioPlan::System));
    assert!(audio_plan(CaptureSource::Monitor, Some(AudioChoice::Window)).is_err());
    assert_eq!(
        audio_plan(CaptureSource::Monitor, Some(AudioChoice::Exclude { apps: vec!["Discord.exe".into()] })),
        Ok(AudioPlan::Exclude { apps: vec!["Discord.exe".into()] })
    );
    // Nomes perigosos são recusados antes de qualquer consulta ao sistema.
    assert!(audio_plan(CaptureSource::Monitor, Some(AudioChoice::App { exe: "..\\..\\x.exe".into() })).is_err());
    assert!(audio_plan(CaptureSource::Monitor, Some(AudioChoice::Exclude { apps: vec!["a;b".into()] })).is_err());
    // Um app que não está aberto recusa a transmissão (em vez de começar muda).
    let e = audio_plan(CaptureSource::Monitor, Some(AudioChoice::App { exe: "NaoExiste123.exe".into() })).unwrap_err();
    assert!(e.contains("não está aberto") || e.contains("Windows"), "{e}");
    // Janela que não existe.
    assert!(audio_plan(CaptureSource::Window { id: 1 }, None).is_err());
}

/// O próprio processo de teste tem janela? Não; mas o app pelo nome do executável é achado.
#[cfg(windows)]
#[test]
fn an_open_app_is_found_by_its_exe_name() {
    use audio_target::{AudioChoice, AudioPlan};
    let me = audio_win::processes().into_iter().find(|p| p.pid == std::process::id()).unwrap();
    match audio_plan(CaptureSource::Monitor, Some(AudioChoice::App { exe: me.exe.clone() })) {
        Ok(AudioPlan::Include { name, .. }) => assert_eq!(name, me.exe),
        // Nomes com caracteres fora da regra (raro em executáveis de teste) são recusados.
        Err(e) => assert!(e.contains("inválido"), "{e}"),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_tv_never_streams_to_us_nor_stops_our_broadcast() {
    let svc = service();
    let (tv, _rx) = tv_link(TvRoute::Webrtc);
    let guard = svc.register_tv(tv_peer(), tv);
    let snap = svc.snapshot();
    assert_eq!(snap.links[0].tv, Some(TvRoute::Webrtc));
    assert_eq!(snap.links[0].peer, "TV LG#4821");
    // Oferta vinda da TV: reconhecida como mensagem de transmissão, mas descartada.
    assert!(svc.on_message(guard.id, Msg::StreamOffer { sid: 1, sdp: SDP.into() }));
    assert!(svc.snapshot().incoming.is_none(), "a TV não transmite para este aparelho");

    let media = MediaPipeline::new(SendParams::for_route(LinkKind::Lan));
    {
        let mut st = svc.lock();
        let mut v = Viewer::invited(1);
        v.phase = ViewerPhase::Watching;
        st.broadcast = Some(broadcast(media, BTreeMap::from([(guard.id, v)]), true));
        st.touch_control = true;
    }
    // Fim de transmissão vindo da TV: ignorado.
    svc.on_message(guard.id, Msg::StreamStop { sid: 9, reason: String::new() });
    assert!(svc.snapshot().outgoing.is_some(), "a TV não encerra a transmissão");
    // Nem com o mouse liberado a TV toca a tela do celular.
    let got = Arc::new(std::sync::Mutex::new(Vec::new()));
    let sink = got.clone();
    svc.set_touch_sink(Arc::new(move |c: &[touch::TouchCmd]| sink.lock().unwrap().extend_from_slice(c)));
    let down = touch::PointerEvent { action: touch::PointerAction::Down, x: 0.5, y: 0.5, dx: 0.0, dy: 0.0, id: 0, pressure: 1.0 };
    svc.on_viewer_event(9, guard.id, 1, ViewerEvent::Pointer(down));
    assert!(got.lock().unwrap().is_empty(), "uma TV nunca toca a tela");
}

#[test]
fn a_tv_input_channel_never_reaches_the_hub() {
    use crate::protocol::{buttons, InputPacket, PadState};
    let backend = Arc::new(MockBackend::default());
    let hub = Arc::new(Hub::new(backend.clone()));
    let router = InputRouter::disabled(hub.clone());
    let mut msg = vec![0u8];
    msg.extend_from_slice(&InputPacket { flags: 1, state: PadState { buttons: buttons::A, ..Default::default() }, seq: 1 }.encode());
    for idx in 0..8u8 {
        msg[0] = idx;
        router.apply(&msg);
    }
    assert!(hub.snapshot().slots.iter().all(|s| s.device.is_none()), "nenhum slot ocupado pela TV");
    assert!(backend.handles().is_empty());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_approved_tv_on_the_mse_route_joins_a_running_broadcast() {
    let svc = service();
    let media = MediaPipeline::new(SendParams::for_route(LinkKind::Lan));
    svc.lock().broadcast = Some(broadcast(media, BTreeMap::new(), false));
    let (tv, _rx) = tv_link(TvRoute::Mse);
    let guard = svc.register_tv(tv_peer(), tv);
    // Aprovada com a transmissão no ar: entra sozinha, pela rota MSE (sem oferta WebRTC).
    let deadline = tokio::time::Instant::now() + Duration::from_secs(5);
    loop {
        let phase = svc.snapshot().outgoing.unwrap().viewers.first().map(|v| v.phase);
        if phase == Some(ViewerPhase::Connecting) {
            break;
        }
        assert!(tokio::time::Instant::now() < deadline, "a TV não entrou: {phase:?}");
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    assert!(matches!(svc.lock().broadcast.as_ref().unwrap().viewers[&guard.id].conn, Some(Conn::Mse(_))));
    // A sessão da TV caiu: ela sai da transmissão.
    drop(guard);
    assert!(svc.snapshot().outgoing.unwrap().viewers.is_empty());
    assert!(svc.snapshot().links.is_empty());
}
