//! Abstração de controle virtual.
//!
//! - Windows: controles Xbox 360 virtuais via driver ViGEmBus (`vigem-client`).
//! - Linux/macOS: backend simulado (`MockBackend`), só para desenvolvimento.
//!   Ele guarda o último estado recebido e não cria nenhum dispositivo real.

use std::sync::{Arc, Mutex};

use serde::Serialize;

use crate::protocol::PadState;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum BackendKind {
    Vigem,
    #[cfg_attr(all(windows, not(test)), allow(dead_code))]
    Mock,
}

/// Um controle virtual conectado ao sistema. Ao ser descartado (`drop`),
/// o controle é desconectado do sistema.
pub trait VirtualPad: Send {
    fn update(&mut self, state: &PadState) -> Result<(), String>;
    /// Índice do XInput (0 a 3) que o Windows atribuiu, se conhecido.
    fn xinput_index(&mut self) -> Option<u32>;
}

pub trait PadBackend: Send + Sync {
    fn kind(&self) -> BackendKind;
    fn create(&self) -> Result<Box<dyn VirtualPad>, String>;
}

/// Backend padrão para o sistema atual.
pub fn default_backend() -> Arc<dyn PadBackend> {
    #[cfg(windows)]
    {
        Arc::new(vigem::VigemBackend::default())
    }
    #[cfg(not(windows))]
    {
        Arc::new(MockBackend::default())
    }
}

// ---------------------------------------------------------------------------
// Mock
// ---------------------------------------------------------------------------

/// Backend simulado. Cada controle criado registra seu último estado em
/// `last_states`, o que permite testar o fluxo inteiro sem driver.
/// No Windows ele só é usado pelos testes.
#[derive(Default)]
#[cfg_attr(all(windows, not(test)), allow(dead_code))]
pub struct MockBackend {
    pub last_states: Arc<Mutex<Vec<Arc<Mutex<PadState>>>>>,
}

#[cfg_attr(all(windows, not(test)), allow(dead_code))]
struct MockPad {
    state: Arc<Mutex<PadState>>,
}

impl PadBackend for MockBackend {
    fn kind(&self) -> BackendKind {
        BackendKind::Mock
    }

    fn create(&self) -> Result<Box<dyn VirtualPad>, String> {
        let state = Arc::new(Mutex::new(PadState::default()));
        self.last_states.lock().unwrap_or_else(|p| p.into_inner()).push(state.clone());
        Ok(Box::new(MockPad { state }))
    }
}

impl VirtualPad for MockPad {
    fn update(&mut self, state: &PadState) -> Result<(), String> {
        *self.state.lock().unwrap_or_else(|p| p.into_inner()) = *state;
        Ok(())
    }

    fn xinput_index(&mut self) -> Option<u32> {
        None
    }
}

// ---------------------------------------------------------------------------
// ViGEmBus (Windows)
// ---------------------------------------------------------------------------

#[cfg(windows)]
mod vigem {
    use super::*;
    use vigem_client::{Client, TargetId, XButtons, XGamepad, Xbox360Wired};

    const DRIVER_MISSING: &str =
        "Driver ViGEmBus não encontrado. Instale-o para que os jogos vejam os controles.";

    /// Conecta ao driver na primeira criação de controle e reaproveita a
    /// conexão. Se o driver não estiver instalado, tenta de novo na próxima
    /// vez (o usuário pode instalá-lo com o app aberto).
    #[derive(Default)]
    pub struct VigemBackend {
        client: Mutex<Option<Arc<Client>>>,
    }

    impl VigemBackend {
        fn client(&self) -> Result<Arc<Client>, String> {
            let mut guard = self.client.lock().unwrap_or_else(|p| p.into_inner());
            if let Some(c) = guard.as_ref() {
                return Ok(c.clone());
            }
            let client = Arc::new(Client::connect().map_err(|e| match e {
                vigem_client::Error::BusNotFound => DRIVER_MISSING.to_owned(),
                other => format!("Falha ao conectar ao ViGEmBus: {other}"),
            })?);
            *guard = Some(client.clone());
            Ok(client)
        }
    }

    struct VigemPad(Xbox360Wired<Arc<Client>>);

    // SAFETY: `Xbox360Wired` guarda HANDLEs do Windows (dispositivo e evento),
    // que podem ser usados de qualquer thread. Todo acesso a um `VigemPad`
    // passa pelo mutex do `Hub`, então nunca há uso concorrente.
    unsafe impl Send for VigemPad {}

    impl PadBackend for VigemBackend {
        fn kind(&self) -> BackendKind {
            BackendKind::Vigem
        }

        fn create(&self) -> Result<Box<dyn VirtualPad>, String> {
            let client = self.client()?;
            let mut target = Xbox360Wired::new(client, TargetId::XBOX360_WIRED);
            target.plugin().map_err(|e| format!("Falha ao criar controle virtual: {e}"))?;
            target
                .wait_ready()
                .map_err(|e| format!("Controle virtual não ficou pronto: {e}"))?;
            Ok(Box::new(VigemPad(target)))
        }
    }

    impl VirtualPad for VigemPad {
        fn update(&mut self, s: &PadState) -> Result<(), String> {
            let report = XGamepad {
                buttons: XButtons { raw: s.buttons },
                left_trigger: s.lt,
                right_trigger: s.rt,
                thumb_lx: s.lx,
                thumb_ly: s.ly,
                thumb_rx: s.rx,
                thumb_ry: s.ry,
            };
            self.0.update(&report).map_err(|e| e.to_string())
        }

        fn xinput_index(&mut self) -> Option<u32> {
            self.0.get_user_index().ok()
        }
    }

    impl Drop for VigemPad {
        fn drop(&mut self) {
            // Solta tudo antes de desconectar, para o jogo não ficar com
            // um botão "preso".
            let _ = self.0.update(&XGamepad::default());
            let _ = self.0.unplug();
        }
    }
}
