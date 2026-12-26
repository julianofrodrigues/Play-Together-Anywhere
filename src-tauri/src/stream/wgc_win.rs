//! Captura de uma janela com Windows Graphics Capture (Windows 10 1903 ou mais novo).
//!
//! Só a janela escolhida entra na transmissão: notificações, outras janelas
//! por cima e a área de trabalho ficam de fora. Funciona com jogos DirectX,
//! Vulkan e OpenGL e com emuladores em janela ou em tela cheia sem borda.
//!
//! Também lista as janelas que dá para escolher (`list_windows`).

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{Duration, Instant};

use windows::core::{Interface, BOOL};
use windows::Foundation::TypedEventHandler;
use windows::Graphics::Capture::{Direct3D11CaptureFramePool, GraphicsCaptureItem, GraphicsCaptureSession};
use windows::Graphics::DirectX::Direct3D11::IDirect3DDevice;
use windows::Graphics::DirectX::DirectXPixelFormat;
use windows::Graphics::SizeInt32;
use windows::Win32::Foundation::{CloseHandle, HMODULE, HWND, LPARAM, RECT};
use windows::Win32::Graphics::Direct3D::D3D_DRIVER_TYPE_HARDWARE;
use windows::Win32::Graphics::Direct3D11::{
    D3D11CreateDevice, ID3D11Device, ID3D11DeviceContext, ID3D11Texture2D, D3D11_CREATE_DEVICE_BGRA_SUPPORT,
    D3D11_SDK_VERSION, D3D11_TEXTURE2D_DESC,
};
use windows::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DWMWA_CLOAKED};
use windows::Win32::Graphics::Dxgi::IDXGIDevice;
use windows::Win32::System::Threading::{
    OpenProcess, QueryFullProcessImageNameW, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::Win32::System::WinRT::Direct3D11::{CreateDirect3D11DeviceFromDXGIDevice, IDirect3DDxgiInterfaceAccess};
use windows::Win32::System::WinRT::Graphics::Capture::IGraphicsCaptureItemInterop;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumWindows, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowRect, GetWindowTextLengthW, GetWindowTextW,
    GetWindowThreadProcessId, IsIconic, IsWindow, IsWindowVisible, GWL_EXSTYLE, GW_OWNER, WS_EX_TOOLWINDOW,
};

use super::capture_win::{err, FrameSource, Readback};
use super::WindowInfo;

const PIXEL_FORMAT: DirectXPixelFormat = DirectXPixelFormat::B8G8R8A8UIntNormalized;

fn hwnd(id: u64) -> HWND {
    HWND(id as usize as *mut core::ffi::c_void)
}

/// O Windows deixa capturar janelas (Windows 10 1903 ou mais novo).
pub fn supported() -> bool {
    GraphicsCaptureSession::IsSupported().unwrap_or(false)
}

unsafe extern "system" fn collect(h: HWND, lparam: LPARAM) -> BOOL {
    let list = &mut *(lparam.0 as *mut Vec<HWND>);
    list.push(h);
    BOOL(1)
}

fn process_name(pid: u32) -> String {
    unsafe {
        let Ok(handle) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return String::new() };
        let mut buf = [0u16; 512];
        let mut len = buf.len() as u32;
        let ok = QueryFullProcessImageNameW(handle, PROCESS_NAME_WIN32, windows::core::PWSTR(buf.as_mut_ptr()), &mut len).is_ok();
        let _ = CloseHandle(handle);
        if !ok {
            return String::new();
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]);
        path.rsplit(['\\', '/']).next().unwrap_or_default().to_owned()
    }
}

/// Janela de aplicativo que o usuário reconheceria na barra de tarefas.
fn describe(h: HWND) -> Option<WindowInfo> {
    unsafe {
        if !IsWindowVisible(h).as_bool() || GetWindow(h, GW_OWNER).is_ok() {
            return None;
        }
        if (GetWindowLongPtrW(h, GWL_EXSTYLE) as u32) & WS_EX_TOOLWINDOW.0 != 0 {
            return None;
        }
        // Janelas "escondidas" pelo Windows (apps UWP suspensos, outras áreas de trabalho).
        let mut cloaked = 0u32;
        if DwmGetWindowAttribute(h, DWMWA_CLOAKED, &mut cloaked as *mut u32 as *mut _, 4).is_ok() && cloaked != 0 {
            return None;
        }
        let len = GetWindowTextLengthW(h);
        if len <= 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize + 1];
        let n = GetWindowTextW(h, &mut buf);
        let title = String::from_utf16_lossy(&buf[..n.max(0) as usize]).trim().to_owned();
        if title.is_empty() || title == "Program Manager" {
            return None;
        }
        let mut pid = 0u32;
        GetWindowThreadProcessId(h, Some(&mut pid));
        // O próprio app não aparece na lista.
        if pid == std::process::id() {
            return None;
        }
        let mut r = RECT::default();
        let _ = GetWindowRect(h, &mut r);
        let (w, hgt) = ((r.right - r.left).max(0) as u32, (r.bottom - r.top).max(0) as u32);
        let minimized = IsIconic(h).as_bool();
        if !minimized && (w < 64 || hgt < 64) {
            return None;
        }
        Some(WindowInfo {
            id: h.0 as usize as u64,
            title: title.chars().take(200).collect(),
            process: process_name(pid),
            width: w,
            height: hgt,
            minimized,
            pid,
        })
    }
}

/// Janelas abertas que dá para transmitir, na ordem da mais recente para a mais antiga.
pub fn list_windows() -> Vec<WindowInfo> {
    let mut handles: Vec<HWND> = Vec::new();
    unsafe {
        let _ = EnumWindows(Some(collect), LPARAM(&mut handles as *mut Vec<HWND> as isize));
    }
    handles.into_iter().filter_map(describe).collect()
}

/// Confere se `id` ainda é uma das janelas da lista (o valor vem do frontend).
pub fn find_window(id: u64) -> Option<WindowInfo> {
    if id == 0 || !unsafe { IsWindow(Some(hwnd(id))) }.as_bool() {
        return None;
    }
    describe(hwnd(id))
}

/// (v0.4.4) Situação da janela escolhida para transmitir.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WindowState {
    /// A janela foi destruída (o jogo ou o app foi fechado).
    Gone,
    /// Minimizada na barra de tarefas.
    Minimized,
    /// Aberta, mas outro programa está em primeiro plano.
    Background,
    /// Aberta e em primeiro plano (ela, ou outra janela do mesmo programa).
    Foreground,
}

/// (v0.4.4) Consulta barata (três chamadas do Windows), feita a cada 100 ms pela captura.
///
/// Usa `IsWindow` em vez de `find_window`: um jogo que esconde a janela por um instante
/// (carregando, trocando de modo de vídeo) não conta como "fechado". Só a janela
/// destruída conta.
pub fn window_state(id: u64) -> WindowState {
    unsafe {
        let h = hwnd(id);
        if id == 0 || !IsWindow(Some(h)).as_bool() {
            return WindowState::Gone;
        }
        if IsIconic(h).as_bool() {
            return WindowState::Minimized;
        }
        let fg = GetForegroundWindow();
        if fg == h {
            return WindowState::Foreground;
        }
        // Outra janela do mesmo programa (menu, caixa de diálogo do jogo) também vale.
        let (mut pid, mut fg_pid) = (0u32, 0u32);
        GetWindowThreadProcessId(h, Some(&mut pid));
        if !fg.is_invalid() {
            GetWindowThreadProcessId(fg, Some(&mut fg_pid));
        }
        if pid != 0 && pid == fg_pid {
            WindowState::Foreground
        } else {
            WindowState::Background
        }
    }
}

pub struct WindowCapturer {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    d3d: IDirect3DDevice,
    // Mantidos vivos enquanto a captura roda.
    _item: GraphicsCaptureItem,
    pool: Direct3D11CaptureFramePool,
    session: GraphicsCaptureSession,
    size: SizeInt32,
    closed: Arc<AtomicBool>,
    readback: Readback,
}

impl WindowCapturer {
    pub fn new(id: u64) -> Result<Self, String> {
        if !supported() {
            return Err("Este Windows não permite capturar janelas (precisa do Windows 10 versão 1903 ou mais novo). Escolha \"Tela inteira\".".into());
        }
        if find_window(id).is_none() {
            return Err("A janela escolhida não está mais aberta.".into());
        }
        unsafe {
            let mut device = None;
            let mut context = None;
            D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                None,
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            )
            .map_err(|e| err("Falha ao abrir a placa de vídeo", e))?;
            let device: ID3D11Device = device.ok_or("Placa de vídeo indisponível.")?;
            let context = context.ok_or("Placa de vídeo indisponível.")?;
            let dxgi: IDXGIDevice = device.cast().map_err(|e| err("Placa de vídeo", e))?;
            let d3d: IDirect3DDevice = CreateDirect3D11DeviceFromDXGIDevice(&dxgi)
                .and_then(|i| i.cast())
                .map_err(|e| err("Placa de vídeo", e))?;

            let interop = windows::core::factory::<GraphicsCaptureItem, IGraphicsCaptureItemInterop>()
                .map_err(|e| err("Captura de janela indisponível", e))?;
            let item: GraphicsCaptureItem =
                interop.CreateForWindow(hwnd(id)).map_err(|e| err("Esta janela não pode ser capturada", e))?;
            let size = item.Size().map_err(|e| err("Janela", e))?;
            let pool = Direct3D11CaptureFramePool::CreateFreeThreaded(&d3d, PIXEL_FORMAT, 2, size)
                .map_err(|e| err("Captura de janela", e))?;
            let session = pool.CreateCaptureSession(&item).map_err(|e| err("Captura de janela", e))?;
            // Sem o cursor (como na tela inteira) e, no Windows 11, sem a borda amarela.
            let _ = session.SetIsCursorCaptureEnabled(false);
            let _ = session.SetIsBorderRequired(false);

            let closed = Arc::new(AtomicBool::new(false));
            let flag = closed.clone();
            item.Closed(&TypedEventHandler::new(move |_, _| {
                flag.store(true, Ordering::Relaxed);
                Ok(())
            }))
            .map_err(|e| err("Captura de janela", e))?;
            session.StartCapture().map_err(|e| err("Não foi possível começar a capturar a janela", e))?;

            Ok(Self { device, context, d3d, _item: item, pool, session, size, closed, readback: Readback::default() })
        }
    }
}

impl FrameSource for WindowCapturer {
    fn next_frame(&mut self, timeout_ms: u32, scale: u32, out: &mut Vec<u8>) -> Result<Option<(u32, u32)>, String> {
        let deadline = Instant::now() + Duration::from_millis(timeout_ms as u64);
        loop {
            if self.closed() {
                return Err("A janela transmitida foi fechada.".into());
            }
            // Sem quadro novo, o Windows devolve vazio (erro no windows-rs).
            if let Ok(frame) = self.pool.TryGetNextFrame() {
                let content = frame.ContentSize().map_err(|e| err("Quadro da janela", e))?;
                if content.Width != self.size.Width || content.Height != self.size.Height {
                    // A janela mudou de tamanho: os próximos quadros vêm no tamanho novo.
                    self.size = content;
                    self.pool.Recreate(&self.d3d, PIXEL_FORMAT, 2, content).map_err(|e| err("Captura de janela", e))?;
                }
                unsafe {
                    let surface = frame.Surface().map_err(|e| err("Quadro da janela", e))?;
                    let access: IDirect3DDxgiInterfaceAccess = surface.cast().map_err(|e| err("Quadro da janela", e))?;
                    let tex: ID3D11Texture2D = access.GetInterface().map_err(|e| err("Quadro da janela", e))?;
                    let mut desc = D3D11_TEXTURE2D_DESC::default();
                    tex.GetDesc(&mut desc);
                    let w = (content.Width.max(0) as u32).min(desc.Width);
                    let h = (content.Height.max(0) as u32).min(desc.Height);
                    let size = self.readback.convert(&self.device, &self.context, &tex, w, h, scale, out)?;
                    let _ = frame.Close();
                    return Ok(if size.0 > 0 { Some(size) } else { None });
                }
            }
            if Instant::now() >= deadline {
                return Ok(None);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
    }

    fn source_width(&self) -> u32 {
        self.size.Width.max(0) as u32
    }

    fn closed(&self) -> bool {
        self.closed.load(Ordering::Relaxed)
    }
}

impl Drop for WindowCapturer {
    fn drop(&mut self) {
        let _ = self.session.Close();
        let _ = self.pool.Close();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn window_list_never_includes_this_process_and_ids_round_trip() {
        let list = list_windows();
        for w in &list {
            assert!(!w.title.is_empty());
            let mut pid = 0;
            unsafe { GetWindowThreadProcessId(hwnd(w.id), Some(&mut pid)) };
            assert_ne!(pid, std::process::id());
        }
        // Um id que não é janela não passa pela validação.
        assert!(find_window(0).is_none());
        assert!(find_window(0xDEAD_BEE0).is_none());
        // (v0.4.4) Janela que não existe conta como fechada.
        assert_eq!(window_state(0), WindowState::Gone);
        assert_eq!(window_state(0xDEAD_BEE0), WindowState::Gone);
    }
}
