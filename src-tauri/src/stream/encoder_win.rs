//! Codificação H.264 pelo Media Foundation do Windows.
//!
//! Tenta primeiro os codificadores de hardware da GPU (NVENC da NVIDIA, Quick
//! Sync da Intel, AMF/VCN da AMD), que o driver registra como MFT. Se nenhum
//! aceitar a configuração, usa o codificador por software da Microsoft, que
//! existe em todo Windows 10 e 11.
//!
//! Configuração para baixa latência: perfil Baseline (sem quadros B), taxa
//! constante (CBR), `AVLowLatencyMode` ligado e um quadro-chave a cada
//! `GOP_SECONDS` ou quando o receptor pede (perda de pacotes).
//!
//! (v0.5.4) Buffer de taxa (VBV) de poucos quadros (`vbv_bits`), para o
//! quadro-chave não sair como uma rajada enorme, e pedidos de quadro-chave
//! limitados a um a cada 500 ms (`KeyframeGate`).

use std::mem::ManuallyDrop;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::Arc;
use std::time::{Duration, Instant};

use super::congestion::KeyframeGate;
use super::mailbox::Mailbox;
use super::media::{vbv_bits, GOP_SECONDS};

type Receiver<T> = Mailbox<T>;

use windows::core::{Interface, PWSTR};
use windows::Win32::Foundation::VARIANT_BOOL;
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Variant::{VARIANT, VT_BOOL, VT_UI4};

/// Quadro NV12 vindo da captura.
pub struct RawFrame {
    pub data: Vec<u8>,
    pub width: u32,
    pub height: u32,
    /// Tempo desde o início da transmissão, em unidades de 100 ns.
    pub time: i64,
}

/// Quadro H.264 (Annex B, com códigos de início) pronto para o RTP.
pub struct EncodedFrame {
    pub data: Vec<u8>,
    pub time: i64,
    /// Quadro-chave (IDR). O RTP não precisa saber; usado nos testes.
    #[cfg_attr(not(test), allow(dead_code))]
    pub key: bool,
}

#[derive(Clone, Copy)]
pub struct EncoderParams {
    pub fps: u32,
    pub bitrate: u32,
}

/// Informação mostrada na interface: nome do codificador e se é por GPU.
pub struct EncoderInfo {
    pub name: String,
    pub hardware: bool,
}

fn err(what: &str, e: windows::core::Error) -> String {
    format!("{what}: {} (0x{:08X})", e.message(), e.code().0)
}

fn pack(hi: u32, lo: u32) -> u64 {
    ((hi as u64) << 32) | lo as u64
}

fn variant_u32(v: u32) -> VARIANT {
    let mut var = VARIANT::default();
    unsafe {
        let inner = &mut *var.Anonymous.Anonymous;
        inner.vt = VT_UI4;
        inner.Anonymous.ulVal = v;
    }
    var
}

fn variant_bool(v: bool) -> VARIANT {
    let mut var = VARIANT::default();
    unsafe {
        let inner = &mut *var.Anonymous.Anonymous;
        inner.vt = VT_BOOL;
        inner.Anonymous.boolVal = VARIANT_BOOL(if v { -1 } else { 0 });
    }
    var
}

/// Procura um SPS (NAL tipo 7) no fluxo Annex B.
pub fn has_sps(data: &[u8]) -> bool {
    let mut i = 0;
    while i + 3 < data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            if data[i + 3] & 0x1F == 7 {
                return true;
            }
            i += 3;
        } else {
            i += 1;
        }
    }
    false
}

struct Encoder {
    mft: IMFTransform,
    events: Option<IMFMediaEventGenerator>,
    codec: Option<ICodecAPI>,
    width: u32,
    height: u32,
    fps: u32,
    bitrate: u32,
    sequence_header: Vec<u8>,
    /// (v0.5.4) Limita os quadros-chave pedidos pelos receptores.
    keyframes: KeyframeGate,
}

/// Lista os MFTs de codificação H.264 (hardware ou software).
unsafe fn enum_encoders(hardware: bool) -> Vec<IMFActivate> {
    let input = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_NV12 };
    let output = MFT_REGISTER_TYPE_INFO { guidMajorType: MFMediaType_Video, guidSubtype: MFVideoFormat_H264 };
    let flags = if hardware {
        MFT_ENUM_FLAG_HARDWARE | MFT_ENUM_FLAG_SORTANDFILTER
    } else {
        MFT_ENUM_FLAG_SYNCMFT | MFT_ENUM_FLAG_LOCALMFT | MFT_ENUM_FLAG_SORTANDFILTER
    };
    let mut list: *mut Option<IMFActivate> = std::ptr::null_mut();
    let mut count = 0u32;
    if MFTEnumEx(MFT_CATEGORY_VIDEO_ENCODER, flags, Some(&input), Some(&output), &mut list, &mut count).is_err() || list.is_null() {
        return Vec::new();
    }
    let items = std::slice::from_raw_parts_mut(list, count as usize);
    let out = items.iter_mut().filter_map(|a| a.take()).collect();
    CoTaskMemFree(Some(list as *const _));
    out
}

unsafe fn friendly_name(a: &IMFActivate) -> String {
    let mut p = PWSTR::null();
    let mut len = 0u32;
    if a.GetAllocatedString(&MFT_FRIENDLY_NAME_Attribute, &mut p, &mut len).is_ok() && !p.is_null() {
        let s = p.to_string().unwrap_or_default();
        CoTaskMemFree(Some(p.0 as *const _));
        s
    } else {
        "Codificador H.264".into()
    }
}

impl Encoder {
    unsafe fn configure(mft: IMFTransform, width: u32, height: u32, p: EncoderParams) -> Result<Self, String> {
        let mut events = None;
        if let Ok(attrs) = mft.GetAttributes() {
            if attrs.GetUINT32(&MF_TRANSFORM_ASYNC).unwrap_or(0) != 0 {
                attrs.SetUINT32(&MF_TRANSFORM_ASYNC_UNLOCK, 1).map_err(|e| err("Codificador assíncrono", e))?;
                events = Some(mft.cast::<IMFMediaEventGenerator>().map_err(|e| err("Eventos do codificador", e))?);
            }
            let _ = attrs.SetUINT32(&MF_LOW_LATENCY, 1);
        }

        let codec = mft.cast::<ICodecAPI>().ok();
        // Uns codificadores só aceitam estes valores antes dos tipos de mídia, outros só depois:
        // aplica nos dois momentos (os erros são ignorados).
        let tune = |api: &ICodecAPI| {
            let _ = api.SetValue(&CODECAPI_AVEncCommonRateControlMode, &variant_u32(eAVEncCommonRateControlMode_CBR.0 as u32));
            let _ = api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &variant_u32(p.bitrate));
            let _ = api.SetValue(&CODECAPI_AVLowLatencyMode, &variant_bool(true));
            let _ = api.SetValue(&CODECAPI_AVEncMPVGOPSize, &variant_u32(p.fps * GOP_SECONDS));
            let _ = api.SetValue(&CODECAPI_AVEncMPVDefaultBPictureCount, &variant_u32(0));
            // (v0.5.4) VBV curto: quadros (e quadros-chave) sem rajadas que estouram o Wi-Fi.
            let _ = api.SetValue(&CODECAPI_AVEncCommonBufferSize, &variant_u32(vbv_bits(p.bitrate, p.fps)));
        };
        if let Some(api) = &codec {
            tune(api);
        }

        let mut last_err = String::new();
        let mut ok = false;
        for profile in [eAVEncH264VProfile_Base, eAVEncH264VProfile_Main] {
            let out = MFCreateMediaType().map_err(|e| err("Tipo de mídia", e))?;
            out.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| err("Tipo de mídia", e))?;
            out.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_H264).map_err(|e| err("Tipo de mídia", e))?;
            out.SetUINT32(&MF_MT_AVG_BITRATE, p.bitrate).map_err(|e| err("Tipo de mídia", e))?;
            out.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height)).map_err(|e| err("Tipo de mídia", e))?;
            out.SetUINT64(&MF_MT_FRAME_RATE, pack(p.fps, 1)).map_err(|e| err("Tipo de mídia", e))?;
            out.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1)).map_err(|e| err("Tipo de mídia", e))?;
            out.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(|e| err("Tipo de mídia", e))?;
            out.SetUINT32(&MF_MT_MPEG2_PROFILE, profile.0 as u32).map_err(|e| err("Tipo de mídia", e))?;
            let _ = out.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32);
            let _ = out.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32);
            match mft.SetOutputType(0, &out, 0) {
                Ok(()) => {
                    ok = true;
                    break;
                }
                Err(e) => last_err = err("Formato H.264 recusado", e),
            }
        }
        if !ok {
            return Err(last_err);
        }

        let inp = MFCreateMediaType().map_err(|e| err("Tipo de mídia", e))?;
        inp.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_NV12).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT64(&MF_MT_FRAME_SIZE, pack(width, height)).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT64(&MF_MT_FRAME_RATE, pack(p.fps, 1)).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1)).map_err(|e| err("Tipo de mídia", e))?;
        inp.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32).map_err(|e| err("Tipo de mídia", e))?;
        let _ = inp.SetUINT32(&MF_MT_YUV_MATRIX, MFVideoTransferMatrix_BT709.0 as u32);
        let _ = inp.SetUINT32(&MF_MT_VIDEO_NOMINAL_RANGE, MFNominalRange_16_235.0 as u32);
        mft.SetInputType(0, &inp, 0).map_err(|e| err("Formato NV12 recusado", e))?;
        if let Some(api) = &codec {
            tune(api);
        }

        let mut enc = Self {
            mft,
            events,
            codec,
            width,
            height,
            fps: p.fps,
            bitrate: p.bitrate,
            sequence_header: Vec::new(),
            keyframes: KeyframeGate::default(),
        };
        enc.read_sequence_header();
        enc.mft.ProcessMessage(MFT_MESSAGE_COMMAND_FLUSH, 0).ok();
        enc.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_BEGIN_STREAMING, 0).map_err(|e| err("Início do codificador", e))?;
        enc.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_START_OF_STREAM, 0).map_err(|e| err("Início do codificador", e))?;
        Ok(enc)
    }

    /// SPS/PPS do tipo de saída, para quando o codificador não os repete no quadro-chave.
    unsafe fn read_sequence_header(&mut self) {
        if let Ok(t) = self.mft.GetOutputCurrentType(0) {
            if let Ok(n) = t.GetBlobSize(&MF_MT_MPEG_SEQUENCE_HEADER) {
                let mut buf = vec![0u8; n as usize];
                if t.GetBlob(&MF_MT_MPEG_SEQUENCE_HEADER, &mut buf, None).is_ok() {
                    self.sequence_header = buf;
                }
            }
        }
    }

    /// Antes de cada quadro: quadro-chave pedido pelo receptor e troca de taxa.
    unsafe fn before_frame(&mut self, force_key: &AtomicBool, live_bitrate: &AtomicU32) {
        let Some(api) = &self.codec else { return };
        // (v0.5.4) Um pedido dentro do intervalo mínimo fica pendente (não se perde).
        if self.keyframes.allow(force_key.load(Ordering::Relaxed), Instant::now()) {
            force_key.store(false, Ordering::Relaxed);
            let _ = api.SetValue(&CODECAPI_AVEncVideoForceKeyFrame, &variant_u32(1));
        }
        let want = live_bitrate.load(Ordering::Relaxed);
        if want >= 100_000 && want != self.bitrate {
            self.bitrate = want;
            let _ = api.SetValue(&CODECAPI_AVEncCommonMeanBitRate, &variant_u32(want));
            let _ = api.SetValue(&CODECAPI_AVEncCommonBufferSize, &variant_u32(vbv_bits(want, self.fps)));
        }
    }

    unsafe fn feed(&self, f: &RawFrame) -> Result<(), String> {
        let len = f.data.len() as u32;
        let buf = MFCreateMemoryBuffer(len).map_err(|e| err("Memória", e))?;
        let mut p: *mut u8 = std::ptr::null_mut();
        buf.Lock(&mut p, None, None).map_err(|e| err("Memória", e))?;
        std::ptr::copy_nonoverlapping(f.data.as_ptr(), p, f.data.len());
        buf.Unlock().map_err(|e| err("Memória", e))?;
        buf.SetCurrentLength(len).map_err(|e| err("Memória", e))?;
        let s = MFCreateSample().map_err(|e| err("Memória", e))?;
        s.AddBuffer(&buf).map_err(|e| err("Memória", e))?;
        s.SetSampleTime(f.time).map_err(|e| err("Memória", e))?;
        s.SetSampleDuration(10_000_000 / self.fps.max(1) as i64).map_err(|e| err("Memória", e))?;
        self.mft.ProcessInput(0, &s, 0).map_err(|e| err("Falha ao codificar", e))
    }

    /// Retira um quadro pronto, se houver.
    unsafe fn pull(&mut self) -> Result<Option<EncodedFrame>, String> {
        let info = self.mft.GetOutputStreamInfo(0).map_err(|e| err("Saída do codificador", e))?;
        let provides = info.dwFlags & MFT_OUTPUT_STREAM_PROVIDES_SAMPLES.0 as u32 != 0;
        let sample = if provides {
            None
        } else {
            let size = info.cbSize.max(self.width * self.height * 3 / 2);
            let buf = MFCreateMemoryBuffer(size).map_err(|e| err("Memória", e))?;
            let s = MFCreateSample().map_err(|e| err("Memória", e))?;
            s.AddBuffer(&buf).map_err(|e| err("Memória", e))?;
            Some(s)
        };
        let mut out = [MFT_OUTPUT_DATA_BUFFER {
            dwStreamID: 0,
            pSample: ManuallyDrop::new(sample),
            dwStatus: 0,
            pEvents: ManuallyDrop::new(None),
        }];
        let mut status = 0u32;
        let r = self.mft.ProcessOutput(0, &mut out, &mut status);
        let sample = ManuallyDrop::take(&mut out[0].pSample);
        drop(ManuallyDrop::take(&mut out[0].pEvents));
        match r {
            Ok(()) => {}
            Err(e) if e.code() == MF_E_TRANSFORM_NEED_MORE_INPUT => return Ok(None),
            Err(e) if e.code() == MF_E_TRANSFORM_STREAM_CHANGE => {
                // O codificador mudou o formato de saída: aceita o que ele propõe.
                if let Ok(t) = self.mft.GetOutputAvailableType(0, 0) {
                    self.mft.SetOutputType(0, &t, 0).map_err(|e| err("Troca de formato", e))?;
                }
                self.read_sequence_header();
                return Ok(None);
            }
            Err(e) => return Err(err("Falha ao codificar", e)),
        }
        let Some(sample) = sample else { return Ok(None) };
        let buf = sample.ConvertToContiguousBuffer().map_err(|e| err("Saída do codificador", e))?;
        let mut p: *mut u8 = std::ptr::null_mut();
        let mut len = 0u32;
        buf.Lock(&mut p, None, Some(&mut len)).map_err(|e| err("Saída do codificador", e))?;
        let mut data = std::slice::from_raw_parts(p, len as usize).to_vec();
        let _ = buf.Unlock();
        let key = sample.GetUINT32(&MFSampleExtension_CleanPoint).unwrap_or(0) != 0;
        if key {
            // Quadro-chave do GOP também conta para o intervalo mínimo.
            self.keyframes.mark(Instant::now());
        }
        if key && !self.sequence_header.is_empty() && !has_sps(&data) {
            let mut v = self.sequence_header.clone();
            v.extend_from_slice(&data);
            data = v;
        }
        let time = sample.GetSampleTime().unwrap_or(0);
        Ok(Some(EncodedFrame { data, time, key }))
    }
}

fn open_encoder(width: u32, height: u32, p: EncoderParams) -> Result<(Encoder, EncoderInfo), String> {
    unsafe {
        let mut errors = Vec::new();
        for hardware in [true, false] {
            for a in enum_encoders(hardware) {
                let name = friendly_name(&a);
                let mft = match a.ActivateObject::<IMFTransform>() {
                    Ok(m) => m,
                    Err(e) => {
                        errors.push(format!("{name}: {}", e.message()));
                        continue;
                    }
                };
                match Encoder::configure(mft, width, height, p) {
                    Ok(enc) => return Ok((enc, EncoderInfo { name, hardware })),
                    Err(e) => {
                        let _ = a.ShutdownObject();
                        errors.push(format!("{name}: {e}"));
                    }
                }
            }
        }
        Err(if errors.is_empty() {
            "Nenhum codificador H.264 encontrado no Windows.".into()
        } else {
            format!("Nenhum codificador H.264 aceitou a configuração. {}", errors.join(" | "))
        })
    }
}

/// Laço da thread do codificador. Recebe quadros NV12 de `frames` e entrega os
/// quadros H.264 a `emit`. Termina quando `frames` é fechado ou `stop` liga.
/// Se o tamanho da imagem muda, o codificador é recriado.
/// `live_bitrate` pode mudar durante a transmissão (um amigo pela Internet
/// entrou numa transmissão da rede local): o codificador ajusta sem reiniciar.
pub fn run(
    p: EncoderParams,
    frames: &Receiver<RawFrame>,
    force_key: Arc<AtomicBool>,
    stop: Arc<AtomicBool>,
    live_bitrate: Arc<AtomicU32>,
    mut on_info: impl FnMut(&EncoderInfo, u32, u32),
    mut emit: impl FnMut(EncodedFrame),
) -> Result<(), String> {
    super::com_init();
    unsafe { MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| err("Media Foundation indisponível", e))? };
    let result = (|| {
        let mut pending: Option<RawFrame> = None;
        while !stop.load(Ordering::Relaxed) {
            let first = match pending.take() {
                Some(f) => f,
                None => match frames.recv_timeout(Duration::from_millis(200)) {
                    Ok(f) => f,
                    Err(RecvTimeoutError::Timeout) => continue,
                    Err(RecvTimeoutError::Disconnected) => return Ok(()),
                },
            };
            let now = EncoderParams { bitrate: live_bitrate.load(Ordering::Relaxed).max(100_000), ..p };
            let (mut enc, info) = open_encoder(first.width, first.height, now)?;
            on_info(&info, first.width, first.height);
            pending = Some(first);
            // `pending` volta preenchido quando chega um quadro de outro tamanho.
            match encode_loop(&mut enc, frames, &force_key, &stop, &live_bitrate, &mut pending, &mut emit)? {
                LoopEnd::Stop => return Ok(()),
                LoopEnd::Resize => unsafe {
                    let _ = enc.mft.ProcessMessage(MFT_MESSAGE_NOTIFY_END_STREAMING, 0);
                },
            }
        }
        Ok(())
    })();
    unsafe {
        let _ = MFShutdown();
    }
    result
}

enum LoopEnd {
    Stop,
    Resize,
}

fn encode_loop(
    enc: &mut Encoder,
    frames: &Receiver<RawFrame>,
    force_key: &AtomicBool,
    stop: &AtomicBool,
    live_bitrate: &AtomicU32,
    pending: &mut Option<RawFrame>,
    emit: &mut impl FnMut(EncodedFrame),
) -> Result<LoopEnd, String> {
    let mut need_input = 0u32;
    // Recebe o próximo quadro; `None` = sem quadro agora; Err = fim.
    let next = |pending: &mut Option<RawFrame>, wait: Duration| -> Result<Option<RawFrame>, LoopEnd> {
        if let Some(f) = pending.take() {
            return Ok(Some(f));
        }
        match frames.recv_timeout(wait) {
            Ok(f) => Ok(Some(f)),
            Err(RecvTimeoutError::Timeout) => Ok(None),
            Err(RecvTimeoutError::Disconnected) => Err(LoopEnd::Stop),
        }
    };
    loop {
        if stop.load(Ordering::Relaxed) {
            return Ok(LoopEnd::Stop);
        }
        unsafe {
            if let Some(events) = enc.events.clone() {
                // Codificador assíncrono (GPU): ele avisa quando quer entrada e quando há saída.
                loop {
                    match events.GetEvent(MF_EVENT_FLAG_NO_WAIT) {
                        Ok(ev) => {
                            let t = ev.GetType().unwrap_or(0);
                            if t == METransformNeedInput.0 as u32 {
                                need_input += 1;
                            } else if t == METransformHaveOutput.0 as u32 {
                                if let Some(f) = enc.pull()? {
                                    emit(f);
                                }
                            }
                        }
                        Err(e) if e.code() == MF_E_NO_EVENTS_AVAILABLE => break,
                        Err(e) => return Err(err("Eventos do codificador", e)),
                    }
                }
                if need_input == 0 {
                    std::thread::sleep(Duration::from_millis(1));
                    continue;
                }
                let f = match next(pending, Duration::from_millis(2)) {
                    Ok(Some(f)) => f,
                    Ok(None) => continue,
                    Err(end) => return Ok(end),
                };
                if f.width != enc.width || f.height != enc.height {
                    *pending = Some(f);
                    return Ok(LoopEnd::Resize);
                }
                enc.before_frame(force_key, live_bitrate);
                enc.feed(&f)?;
                need_input -= 1;
            } else {
                // Codificador síncrono (software): entra um quadro, sai o que estiver pronto.
                let f = match next(pending, Duration::from_millis(100)) {
                    Ok(Some(f)) => f,
                    Ok(None) => continue,
                    Err(end) => return Ok(end),
                };
                if f.width != enc.width || f.height != enc.height {
                    *pending = Some(f);
                    return Ok(LoopEnd::Resize);
                }
                enc.before_frame(force_key, live_bitrate);
                match enc.feed(&f) {
                    Ok(()) => {}
                    // Ainda há saída pendente; ela sai abaixo e o quadro é descartado.
                    Err(_) => {}
                }
                while let Some(out) = enc.pull()? {
                    emit(out);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_sps_in_annex_b() {
        assert!(has_sps(&[0, 0, 0, 1, 0x67, 0x42, 0, 0, 1, 0x68]));
        assert!(has_sps(&[0, 0, 1, 0x27]));
        assert!(!has_sps(&[0, 0, 0, 1, 0x65, 0x88, 0x84]));
        assert!(!has_sps(&[]));
    }

    /// Codifica alguns quadros sintéticos com o codificador real do Windows
    /// (GPU, ou software se não houver) e confere que sai H.264 válido.
    #[test]
    fn encodes_real_frames_to_h264() {
        let rx = Arc::new(Mailbox::new());
        let tx = rx.clone();
        let stop = Arc::new(AtomicBool::new(false));
        let key = Arc::new(AtomicBool::new(false));
        let out = Arc::new(std::sync::Mutex::new(Vec::<EncodedFrame>::new()));
        let sink = out.clone();
        let st = stop.clone();
        let h = std::thread::spawn(move || {
            let live = Arc::new(AtomicU32::new(2_000_000));
            run(EncoderParams { fps: 30, bitrate: 2_000_000 }, &rx, key, st, live, |_, _, _| {}, move |f| sink.lock().unwrap().push(f))
        });
        let (w, hgt) = (320u32, 240u32);
        for i in 0..30i64 {
            let mut data = vec![16u8; (w * hgt * 3 / 2) as usize];
            for (j, b) in data.iter_mut().enumerate().take((w * hgt) as usize) {
                *b = ((j as i64 + i * 7) % 220 + 16) as u8;
            }
            tx.put(RawFrame { data, width: w, height: hgt, time: i * 333_333 }).unwrap_or_else(|_| panic!("caixa fechada"));
            // (v0.5.4) A caixa guarda só o quadro mais novo: espera o codificador pegar este
            // antes do próximo (como a captura real, que entrega no ritmo dos FPS).
            let wait = std::time::Instant::now() + Duration::from_secs(2);
            while !tx.is_empty() && std::time::Instant::now() < wait {
                std::thread::sleep(Duration::from_millis(2));
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while out.lock().unwrap().len() < 5 && std::time::Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        stop.store(true, Ordering::Relaxed);
        drop(tx);
        h.join().unwrap().unwrap();
        let frames = out.lock().unwrap();
        assert!(frames.len() >= 5, "só {} quadros", frames.len());
        assert!(frames[0].key, "o primeiro quadro precisa ser quadro-chave");
        assert!(has_sps(&frames[0].data), "o quadro-chave precisa levar o SPS");
        assert!(frames.iter().all(|f| f.data.starts_with(&[0, 0, 0, 1]) || f.data.starts_with(&[0, 0, 1])));
    }
}
