//! Captura de imagem no Windows. Duas fontes, com a mesma interface (`FrameSource`):
//!
//! - **Tela inteira:** DXGI Desktop Duplication do monitor principal. Lê a
//!   imagem que o Windows compõe para o monitor, então funciona igual com
//!   DirectX, Vulkan, OpenGL e emuladores, em janela ou em tela cheia.
//! - **Uma janela:** Windows Graphics Capture (`wgc_win.rs`). Só a janela
//!   escolhida é transmitida, mesmo se outra janela ficar por cima.
//!
//! Nos dois casos o quadro vai da GPU para uma textura de leitura e é
//! convertido para NV12 na CPU (`convert.rs`). Nada é injetado no jogo.

use windows::core::Interface;
use windows::Win32::Foundation::HMODULE;
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_UNKNOWN;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_BOX, D3D11_CPU_ACCESS_READ,
    D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAPPED_SUBRESOURCE, D3D11_MAP_READ, D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
    D3D11_USAGE_STAGING,
};
use windows::Win32::Graphics::Dxgi::Common::{DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC};
use windows::Win32::Graphics::Dxgi::{
    CreateDXGIFactory1, IDXGIAdapter1, IDXGIFactory1, IDXGIOutput1, IDXGIOutputDuplication, IDXGIResource,
    DXGI_ERROR_ACCESS_LOST, DXGI_ERROR_WAIT_TIMEOUT, DXGI_OUTDUPL_FRAME_INFO,
};

use super::convert::bgra_to_nv12;

pub(crate) fn err(what: &str, e: windows::core::Error) -> String {
    format!("{what}: {} (0x{:08X})", e.message(), e.code().0)
}

/// Uma fonte de quadros (monitor ou janela).
pub trait FrameSource {
    /// Espera até `timeout_ms` por um quadro novo e o converte para NV12 em `out`.
    /// `Ok(None)` quando a imagem não mudou no período.
    fn next_frame(&mut self, timeout_ms: u32, scale: u32, out: &mut Vec<u8>) -> Result<Option<(u32, u32)>, String>;
    /// Largura atual da imagem de origem (para decidir a redução).
    fn source_width(&self) -> u32;
    /// A origem deixou de existir (a janela foi fechada).
    fn closed(&self) -> bool {
        false
    }
}

/// Cópia GPU -> CPU e conversão para NV12. Reaproveita a textura de leitura
/// enquanto o tamanho não muda.
#[derive(Default)]
pub struct Readback {
    staging: Option<(ID3D11Texture2D, u32, u32)>,
}

impl Readback {
    /// Copia a região (0, 0, `w`, `h`) de `tex` e converte para NV12.
    ///
    /// # Safety
    /// `tex` precisa ter sido criada por `device`, em BGRA de 8 bits.
    pub unsafe fn convert(
        &mut self,
        device: &ID3D11Device,
        context: &ID3D11DeviceContext,
        tex: &ID3D11Texture2D,
        w: u32,
        h: u32,
        scale: u32,
        out: &mut Vec<u8>,
    ) -> Result<(u32, u32), String> {
        if w < 2 || h < 2 {
            return Ok((0, 0));
        }
        let mut desc = D3D11_TEXTURE2D_DESC::default();
        tex.GetDesc(&mut desc);
        if desc.Format != DXGI_FORMAT_B8G8R8A8_UNORM {
            return Err("Formato de imagem não suportado.".into());
        }
        let (w, h) = (w.min(desc.Width), h.min(desc.Height));
        let staging = match &self.staging {
            Some((t, sw, sh)) if *sw == w && *sh == h => t.clone(),
            _ => {
                let sd = D3D11_TEXTURE2D_DESC {
                    Width: w,
                    Height: h,
                    MipLevels: 1,
                    ArraySize: 1,
                    Format: desc.Format,
                    SampleDesc: DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                    Usage: D3D11_USAGE_STAGING,
                    BindFlags: 0,
                    CPUAccessFlags: D3D11_CPU_ACCESS_READ.0 as u32,
                    MiscFlags: 0,
                };
                let mut t = None;
                device.CreateTexture2D(&sd, None, Some(&mut t)).map_err(|e| err("Memória de vídeo", e))?;
                let t = t.ok_or("Memória de vídeo indisponível.")?;
                self.staging = Some((t.clone(), w, h));
                t
            }
        };
        let region = D3D11_BOX { left: 0, top: 0, front: 0, right: w, bottom: h, back: 1 };
        context.CopySubresourceRegion(&staging, 0, 0, 0, 0, tex, 0, Some(&region));
        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        context.Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped)).map_err(|e| err("Leitura do quadro", e))?;
        let pitch = mapped.RowPitch as usize;
        let bytes = std::slice::from_raw_parts(mapped.pData as *const u8, pitch * h as usize);
        let size = bgra_to_nv12(bytes, pitch, w, h, scale, out);
        context.Unmap(&staging, 0);
        Ok(size)
    }
}

/// Tela inteira: DXGI Desktop Duplication do monitor principal.
pub struct MonitorCapturer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    output: IDXGIOutput1,
    dup: Option<IDXGIOutputDuplication>,
    readback: Readback,
}

impl MonitorCapturer {
    /// Abre a primeira placa de vídeo que tem um monitor ligado (em notebooks
    /// com duas GPUs, a duplicação precisa ser feita na que controla a tela).
    pub fn new() -> Result<Self, String> {
        unsafe {
            let factory: IDXGIFactory1 = CreateDXGIFactory1().map_err(|e| err("DXGI indisponível", e))?;
            let mut i = 0;
            loop {
                let adapter: IDXGIAdapter1 =
                    factory.EnumAdapters1(i).map_err(|_| "Nenhum monitor encontrado para capturar.".to_string())?;
                i += 1;
                let Ok(output) = adapter.EnumOutputs(0) else { continue };
                let output: IDXGIOutput1 = output.cast().map_err(|e| err("Saída de vídeo sem suporte à duplicação", e))?;
                let mut device = None;
                let mut context = None;
                D3D11CreateDevice(
                    &adapter,
                    D3D_DRIVER_TYPE_UNKNOWN,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    None,
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                )
                .map_err(|e| err("Falha ao abrir a placa de vídeo", e))?;
                let mut cap = Self {
                    device: device.ok_or("Placa de vídeo indisponível.")?,
                    context: context.ok_or("Placa de vídeo indisponível.")?,
                    output,
                    dup: None,
                    readback: Readback::default(),
                };
                cap.reset()?;
                return Ok(cap);
            }
        }
    }

    /// (Re)cria a duplicação. Necessário quando o Windows troca de modo de
    /// vídeo, abre a tela do UAC ou um jogo muda para tela cheia.
    fn reset(&mut self) -> Result<(), String> {
        self.dup = None;
        let dup = unsafe { self.output.DuplicateOutput(&self.device) }.map_err(|e| {
            err("Não foi possível capturar a tela (outro programa pode estar usando a duplicação, ou a tela está bloqueada)", e)
        })?;
        self.dup = Some(dup);
        Ok(())
    }
}

impl FrameSource for MonitorCapturer {
    fn next_frame(&mut self, timeout_ms: u32, scale: u32, out: &mut Vec<u8>) -> Result<Option<(u32, u32)>, String> {
        if self.dup.is_none() {
            self.reset()?;
        }
        let dup = self.dup.clone().ok_or("Captura indisponível.")?;
        let mut info = DXGI_OUTDUPL_FRAME_INFO::default();
        let mut resource: Option<IDXGIResource> = None;
        match unsafe { dup.AcquireNextFrame(timeout_ms, &mut info, &mut resource) } {
            Ok(()) => {}
            Err(e) if e.code() == DXGI_ERROR_WAIT_TIMEOUT => return Ok(None),
            Err(e) if e.code() == DXGI_ERROR_ACCESS_LOST => {
                // Recria na próxima chamada; a tela pode estar em transição.
                self.dup = None;
                std::thread::sleep(std::time::Duration::from_millis(50));
                return Ok(None);
            }
            Err(e) => {
                self.dup = None;
                return Err(err("Falha na captura da tela", e));
            }
        }
        // Só o cursor mexeu: a imagem é a mesma.
        let result = if info.LastPresentTime == 0 && info.AccumulatedFrames == 0 {
            Ok(None)
        } else if let Some(resource) = resource {
            unsafe {
                match resource.cast::<ID3D11Texture2D>() {
                    Ok(tex) => {
                        let mut desc = D3D11_TEXTURE2D_DESC::default();
                        tex.GetDesc(&mut desc);
                        self.readback
                            .convert(&self.device, &self.context, &tex, desc.Width, desc.Height, scale, out)
                            .map(Some)
                    }
                    Err(e) => Err(err("Quadro inválido", e)),
                }
            }
        } else {
            Ok(None)
        };
        unsafe {
            let _ = dup.ReleaseFrame();
        }
        result
    }

    fn source_width(&self) -> u32 {
        let Some(dup) = &self.dup else { return 0 };
        unsafe { dup.GetDesc() }.ModeDesc.Width
    }
}
