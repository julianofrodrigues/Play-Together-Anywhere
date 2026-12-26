//! (v0.6.0) Empacotador fMP4 (ISO BMFF fragmentado) para a rota MSE da TV (`mse.rs`).
//!
//! Recebe H.264 em Annex B (o que sai do codificador) e AAC cru, e produz:
//! - o **segmento de inicialização** (`ftyp` + `moov`), uma vez por conexão;
//! - **fragmentos** (`moof` + `mdat`) de uma trilha só, uma amostra de vídeo (ou poucos quadros
//!   de áudio) por fragmento, para o atraso ser de poucos quadros.
//!
//! Tudo aqui é Rust puro, sem dependência do Windows, e coberto por testes que leem de volta as
//! caixas geradas.

/// Relógio das trilhas (ticks por segundo).
pub const VIDEO_TIMESCALE: u32 = 90_000;
pub const AUDIO_TIMESCALE: u32 = 48_000;
pub const VIDEO_TRACK: u32 = 1;
pub const AUDIO_TRACK: u32 = 2;
/// Amostras por quadro AAC-LC.
pub const AAC_FRAME_SAMPLES: u32 = 1024;
/// AudioSpecificConfig do AAC-LC, 48 kHz, estéreo (objeto 2, frequência 3, canais 2).
pub const AAC_LC_48K_STEREO_ASC: [u8; 2] = [0x11, 0x90];

// ---------------------------------------------------------------------------
// H.264 em Annex B
// ---------------------------------------------------------------------------

/// Separa um fluxo Annex B (códigos de início `00 00 01` ou `00 00 00 01`) em unidades NAL,
/// sem os códigos de início.
pub fn nal_units(data: &[u8]) -> Vec<&[u8]> {
    let mut starts = Vec::new();
    let mut i = 0;
    while i + 3 <= data.len() {
        if data[i] == 0 && data[i + 1] == 0 && data[i + 2] == 1 {
            starts.push(i + 3);
            i += 3;
        } else {
            i += 1;
        }
    }
    let mut out = Vec::with_capacity(starts.len());
    for (n, &s) in starts.iter().enumerate() {
        let mut end = starts.get(n + 1).map(|&next| next - 3).unwrap_or(data.len());
        // Zeros finais pertencem ao código de início de 4 bytes (ou ao preenchimento).
        while end > s && data[end - 1] == 0 {
            end -= 1;
        }
        if end > s {
            out.push(&data[s..end]);
        }
    }
    out
}

pub fn nal_type(nal: &[u8]) -> u8 {
    nal.first().map(|b| b & 0x1F).unwrap_or(0)
}

/// O quadro tem uma fatia IDR (quadro-chave)?
pub fn is_keyframe(nals: &[&[u8]]) -> bool {
    nals.iter().any(|n| nal_type(n) == 5)
}

/// Converte para o formato de amostra do MP4: cada NAL com o tamanho em 4 bytes na frente.
/// SPS, PPS e delimitador de acesso ficam de fora (vão no `avcC`).
pub fn to_length_prefixed(nals: &[&[u8]]) -> Vec<u8> {
    let mut out = Vec::new();
    for n in nals {
        if matches!(nal_type(n), 7 | 8 | 9) {
            continue;
        }
        out.extend_from_slice(&(n.len() as u32).to_be_bytes());
        out.extend_from_slice(n);
    }
    out
}

/// Parâmetros do vídeo, tirados do SPS e do PPS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct VideoConfig {
    pub sps: Vec<u8>,
    pub pps: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// Procura SPS e PPS entre as NAL de um quadro-chave.
pub fn video_config(nals: &[&[u8]]) -> Option<VideoConfig> {
    let sps = nals.iter().find(|n| nal_type(n) == 7)?;
    let pps = nals.iter().find(|n| nal_type(n) == 8)?;
    if sps.len() < 4 || sps.len() > 255 || pps.len() > 255 {
        return None;
    }
    let (width, height) = sps_size(sps)?;
    Some(VideoConfig { sps: sps.to_vec(), pps: pps.to_vec(), width, height })
}

struct Bits<'a> {
    d: &'a [u8],
    pos: usize,
}

impl Bits<'_> {
    fn bit(&mut self) -> Option<u32> {
        let byte = *self.d.get(self.pos / 8)?;
        let v = (byte >> (7 - self.pos % 8)) & 1;
        self.pos += 1;
        Some(v as u32)
    }
    fn bits(&mut self, n: u32) -> Option<u32> {
        let mut v = 0;
        for _ in 0..n {
            v = (v << 1) | self.bit()?;
        }
        Some(v)
    }
    fn ue(&mut self) -> Option<u32> {
        let mut zeros = 0;
        while self.bit()? == 0 {
            zeros += 1;
            if zeros > 31 {
                return None;
            }
        }
        Some(((1u64 << zeros) - 1 + self.bits(zeros)? as u64) as u32)
    }
    fn se(&mut self) -> Option<i32> {
        let k = self.ue()?;
        Some(if k % 2 == 1 { (k / 2 + 1) as i32 } else { -((k / 2) as i32) })
    }
}

/// Largura e altura em pixels, lidas do SPS (com o recorte aplicado).
pub fn sps_size(sps: &[u8]) -> Option<(u32, u32)> {
    // Tira os bytes de "prevenção de emulação" (00 00 03) e o cabeçalho da NAL.
    let mut rbsp = Vec::with_capacity(sps.len());
    let mut zeros = 0;
    for &b in &sps[1..] {
        if zeros >= 2 && b == 3 {
            zeros = 0;
            continue;
        }
        zeros = if b == 0 { zeros + 1 } else { 0 };
        rbsp.push(b);
    }
    let mut r = Bits { d: &rbsp, pos: 0 };
    let profile = r.bits(8)?;
    r.bits(16)?; // restrições e nível
    r.ue()?; // id do SPS
    let mut chroma = 1;
    if matches!(profile, 100 | 110 | 122 | 244 | 44 | 83 | 86 | 118 | 128 | 138 | 139 | 134 | 135) {
        chroma = r.ue()?;
        if chroma == 3 {
            r.bit()?;
        }
        r.ue()?;
        r.ue()?;
        r.bit()?;
        if r.bit()? == 1 {
            for i in 0..(if chroma != 3 { 8 } else { 12 }) {
                if r.bit()? == 1 {
                    let size = if i < 6 { 16 } else { 64 };
                    let (mut last, mut next) = (8i32, 8i32);
                    for _ in 0..size {
                        if next != 0 {
                            next = (last + r.se()? + 256) % 256;
                        }
                        last = if next == 0 { last } else { next };
                    }
                }
            }
        }
    }
    r.ue()?; // log2_max_frame_num
    match r.ue()? {
        0 => {
            r.ue()?;
        }
        1 => {
            r.bit()?;
            r.se()?;
            r.se()?;
            for _ in 0..r.ue()? {
                r.se()?;
            }
        }
        _ => {}
    }
    r.ue()?; // max_num_ref_frames
    r.bit()?;
    let w_mbs = r.ue()? + 1;
    let h_units = r.ue()? + 1;
    let frame_mbs_only = r.bit()?;
    if frame_mbs_only == 0 {
        r.bit()?;
    }
    r.bit()?;
    let (mut cl, mut cr, mut ct, mut cb) = (0, 0, 0, 0);
    if r.bit()? == 1 {
        cl = r.ue()?;
        cr = r.ue()?;
        ct = r.ue()?;
        cb = r.ue()?;
    }
    let (ux, uy) = if chroma == 0 { (1, 2 - frame_mbs_only) } else { (2, 2 * (2 - frame_mbs_only)) };
    let width = (w_mbs * 16).checked_sub((cl + cr) * ux)?;
    let height = (h_units * 16 * (2 - frame_mbs_only)).checked_sub((ct + cb) * uy)?;
    (width > 0 && height > 0 && width <= 16384 && height <= 16384).then_some((width, height))
}

// ---------------------------------------------------------------------------
// Caixas
// ---------------------------------------------------------------------------

fn bx(kind: &[u8; 4], body: &[u8]) -> Vec<u8> {
    let mut v = Vec::with_capacity(body.len() + 8);
    v.extend_from_slice(&((body.len() + 8) as u32).to_be_bytes());
    v.extend_from_slice(kind);
    v.extend_from_slice(body);
    v
}

fn full(kind: &[u8; 4], version: u8, flags: u32, body: &[u8]) -> Vec<u8> {
    let mut b = vec![version];
    b.extend_from_slice(&flags.to_be_bytes()[1..]);
    b.extend_from_slice(body);
    bx(kind, &b)
}

fn cat(parts: &[Vec<u8>]) -> Vec<u8> {
    parts.concat()
}

fn u16b(v: u16) -> [u8; 2] {
    v.to_be_bytes()
}
fn u32b(v: u32) -> [u8; 4] {
    v.to_be_bytes()
}

const MATRIX: [u32; 9] = [0x0001_0000, 0, 0, 0, 0x0001_0000, 0, 0, 0, 0x4000_0000];

fn mvhd() -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&u32b(0)); // criação
    b.extend_from_slice(&u32b(0)); // modificação
    b.extend_from_slice(&u32b(1000)); // escala
    b.extend_from_slice(&u32b(0)); // duração
    b.extend_from_slice(&u32b(0x0001_0000)); // taxa 1,0
    b.extend_from_slice(&u16b(0x0100)); // volume 1,0
    b.extend_from_slice(&[0; 10]);
    for m in MATRIX {
        b.extend_from_slice(&u32b(m));
    }
    b.extend_from_slice(&[0; 24]);
    b.extend_from_slice(&u32b(3)); // próximo id de trilha
    full(b"mvhd", 0, 0, &b)
}

fn tkhd(track: u32, audio: bool, w: u32, h: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&u32b(0));
    b.extend_from_slice(&u32b(0));
    b.extend_from_slice(&u32b(track));
    b.extend_from_slice(&u32b(0));
    b.extend_from_slice(&u32b(0)); // duração
    b.extend_from_slice(&[0; 8]);
    b.extend_from_slice(&u16b(0)); // camada
    b.extend_from_slice(&u16b(0));
    b.extend_from_slice(&u16b(if audio { 0x0100 } else { 0 }));
    b.extend_from_slice(&u16b(0));
    for m in MATRIX {
        b.extend_from_slice(&u32b(m));
    }
    b.extend_from_slice(&u32b(w << 16));
    b.extend_from_slice(&u32b(h << 16));
    full(b"tkhd", 0, 7, &b)
}

fn mdhd(timescale: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&u32b(0));
    b.extend_from_slice(&u32b(0));
    b.extend_from_slice(&u32b(timescale));
    b.extend_from_slice(&u32b(0));
    b.extend_from_slice(&u16b(0x55C4)); // "und"
    b.extend_from_slice(&u16b(0));
    full(b"mdhd", 0, 0, &b)
}

fn hdlr(kind: &[u8; 4], name: &str) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&u32b(0));
    b.extend_from_slice(kind);
    b.extend_from_slice(&[0; 12]);
    b.extend_from_slice(name.as_bytes());
    b.push(0);
    full(b"hdlr", 0, 0, &b)
}

fn dinf() -> Vec<u8> {
    let url = full(b"url ", 0, 1, &[]);
    let mut dref = u32b(1).to_vec();
    dref.extend_from_slice(&url);
    bx(b"dinf", &full(b"dref", 0, 0, &dref))
}

fn empty_tables() -> Vec<u8> {
    cat(&[
        full(b"stts", 0, 0, &u32b(0)),
        full(b"stsc", 0, 0, &u32b(0)),
        full(b"stsz", 0, 0, &[0; 8]),
        full(b"stco", 0, 0, &u32b(0)),
    ])
}

fn avc_c(v: &VideoConfig) -> Vec<u8> {
    let mut b = vec![1, v.sps[1], v.sps[2], v.sps[3], 0xFF, 0xE1];
    b.extend_from_slice(&u16b(v.sps.len() as u16));
    b.extend_from_slice(&v.sps);
    b.push(1);
    b.extend_from_slice(&u16b(v.pps.len() as u16));
    b.extend_from_slice(&v.pps);
    bx(b"avcC", &b)
}

fn video_trak(v: &VideoConfig) -> Vec<u8> {
    let mut avc1 = vec![0; 6];
    avc1.extend_from_slice(&u16b(1));
    avc1.extend_from_slice(&[0; 16]);
    avc1.extend_from_slice(&u16b(v.width as u16));
    avc1.extend_from_slice(&u16b(v.height as u16));
    avc1.extend_from_slice(&u32b(0x0048_0000));
    avc1.extend_from_slice(&u32b(0x0048_0000));
    avc1.extend_from_slice(&u32b(0));
    avc1.extend_from_slice(&u16b(1));
    avc1.extend_from_slice(&[0; 32]);
    avc1.extend_from_slice(&u16b(0x0018));
    avc1.extend_from_slice(&0xFFFFu16.to_be_bytes());
    avc1.extend_from_slice(&avc_c(v));
    let mut stsd = u32b(1).to_vec();
    stsd.extend_from_slice(&bx(b"avc1", &avc1));
    let stbl = bx(b"stbl", &cat(&[full(b"stsd", 0, 0, &stsd), empty_tables()]));
    let minf = bx(b"minf", &cat(&[full(b"vmhd", 0, 1, &[0; 8]), dinf(), stbl]));
    let mdia = bx(b"mdia", &cat(&[mdhd(VIDEO_TIMESCALE), hdlr(b"vide", "VideoHandler"), minf]));
    bx(b"trak", &cat(&[tkhd(VIDEO_TRACK, false, v.width, v.height), mdia]))
}

fn esds(asc: &[u8]) -> Vec<u8> {
    // ES_Descriptor > DecoderConfigDescriptor > DecoderSpecificInfo, e SLConfigDescriptor.
    let mut dsi = vec![0x05, asc.len() as u8];
    dsi.extend_from_slice(asc);
    let mut dcd = vec![0x40, 0x15, 0, 0, 0];
    dcd.extend_from_slice(&u32b(0));
    dcd.extend_from_slice(&u32b(0));
    dcd.extend_from_slice(&dsi);
    let mut es = u16b(AUDIO_TRACK as u16).to_vec();
    es.push(0);
    es.push(0x04);
    es.push(dcd.len() as u8);
    es.extend_from_slice(&dcd);
    es.extend_from_slice(&[0x06, 0x01, 0x02]);
    let mut body = vec![0x03, es.len() as u8];
    body.extend_from_slice(&es);
    full(b"esds", 0, 0, &body)
}

fn audio_trak(asc: &[u8]) -> Vec<u8> {
    let mut mp4a = vec![0; 6];
    mp4a.extend_from_slice(&u16b(1));
    mp4a.extend_from_slice(&[0; 8]);
    mp4a.extend_from_slice(&u16b(2)); // canais
    mp4a.extend_from_slice(&u16b(16)); // bits por amostra
    mp4a.extend_from_slice(&u32b(0));
    mp4a.extend_from_slice(&u32b(AUDIO_TIMESCALE << 16));
    mp4a.extend_from_slice(&esds(asc));
    let mut stsd = u32b(1).to_vec();
    stsd.extend_from_slice(&bx(b"mp4a", &mp4a));
    let stbl = bx(b"stbl", &cat(&[full(b"stsd", 0, 0, &stsd), empty_tables()]));
    let minf = bx(b"minf", &cat(&[full(b"smhd", 0, 0, &[0; 4]), dinf(), stbl]));
    let mdia = bx(b"mdia", &cat(&[mdhd(AUDIO_TIMESCALE), hdlr(b"soun", "SoundHandler"), minf]));
    bx(b"trak", &cat(&[tkhd(AUDIO_TRACK, true, 0, 0), mdia]))
}

fn trex(track: u32) -> Vec<u8> {
    let mut b = Vec::new();
    b.extend_from_slice(&u32b(track));
    b.extend_from_slice(&u32b(1));
    b.extend_from_slice(&[0; 12]);
    full(b"trex", 0, 0, &b)
}

/// Segmento de inicialização: `ftyp` + `moov` com a trilha de vídeo e, se houver, a de áudio.
pub fn init_segment(video: &VideoConfig, aac_asc: Option<&[u8]>) -> Vec<u8> {
    let mut ftyp = b"iso5".to_vec();
    ftyp.extend_from_slice(&u32b(512));
    for brand in [b"iso5", b"iso6", b"avc1", b"mp41"] {
        ftyp.extend_from_slice(brand);
    }
    let mut traks = vec![video_trak(video)];
    let mut mvex = vec![trex(VIDEO_TRACK)];
    if let Some(asc) = aac_asc {
        traks.push(audio_trak(asc));
        mvex.push(trex(AUDIO_TRACK));
    }
    let moov = bx(b"moov", &cat(&[mvhd(), cat(&traks), bx(b"mvex", &cat(&mvex))]));
    cat(&[bx(b"ftyp", &ftyp), moov])
}

/// Uma amostra de um fragmento.
pub struct Sample<'a> {
    pub data: &'a [u8],
    /// Duração em ticks da escala da trilha.
    pub duration: u32,
    /// Quadro-chave (sempre `true` no áudio).
    pub sync: bool,
}

/// Fragmento (`moof` + `mdat`) de uma trilha.
pub fn fragment(sequence: u32, track: u32, base_decode_time: u64, samples: &[Sample]) -> Vec<u8> {
    let build = |data_offset: i32| {
        let mfhd = full(b"mfhd", 0, 0, &u32b(sequence));
        let tfhd = full(b"tfhd", 0, 0x02_0000, &u32b(track));
        let tfdt = full(b"tfdt", 1, 0, &base_decode_time.to_be_bytes());
        let mut trun = u32b(samples.len() as u32).to_vec();
        trun.extend_from_slice(&data_offset.to_be_bytes());
        for s in samples {
            trun.extend_from_slice(&u32b(s.duration));
            trun.extend_from_slice(&u32b(s.data.len() as u32));
            trun.extend_from_slice(&u32b(if s.sync { 0x0200_0000 } else { 0x0101_0000 }));
        }
        let trun = full(b"trun", 0, 0x0000_0701, &trun);
        bx(b"moof", &cat(&[mfhd, bx(b"traf", &cat(&[tfhd, tfdt, trun]))]))
    };
    let moof_len = build(0).len();
    let moof = build((moof_len + 8) as i32);
    let payload: usize = samples.iter().map(|s| s.data.len()).sum();
    let mut out = Vec::with_capacity(moof.len() + 8 + payload);
    out.extend_from_slice(&moof);
    out.extend_from_slice(&u32b((payload + 8) as u32));
    out.extend_from_slice(b"mdat");
    for s in samples {
        out.extend_from_slice(s.data);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Escritor de bits só para os testes (monta um SPS conhecido).
    #[derive(Default)]
    struct W {
        bits: Vec<u8>,
    }
    impl W {
        fn put(&mut self, v: u32, n: u32) {
            for i in (0..n).rev() {
                self.bits.push(((v >> i) & 1) as u8);
            }
        }
        fn ue(&mut self, v: u32) {
            let x = v + 1;
            let len = 32 - x.leading_zeros();
            self.put(0, len - 1);
            self.put(x, len);
        }
        fn bytes(&self) -> Vec<u8> {
            let mut out = vec![0x67];
            let mut bits = self.bits.clone();
            bits.push(1); // bit de parada
            while bits.len() % 8 != 0 {
                bits.push(0);
            }
            for c in bits.chunks(8) {
                out.push(c.iter().fold(0, |a, b| (a << 1) | b));
            }
            out
        }
    }

    fn sps(profile: u32, w: u32, h: u32, crop_bottom: u32) -> Vec<u8> {
        let mut s = W::default();
        s.put(profile, 8);
        s.put(0, 8);
        s.put(31, 8);
        s.ue(0);
        if profile >= 100 {
            s.ue(1);
            s.ue(0);
            s.ue(0);
            s.put(0, 1);
            s.put(0, 1);
        }
        s.ue(0); // log2_max_frame_num - 4
        s.ue(2); // poc type
        s.ue(1); // refs
        s.put(0, 1);
        s.ue(w / 16 - 1);
        s.ue(h.div_ceil(16) - 1);
        s.put(1, 1); // frame_mbs_only
        s.put(1, 1); // direct_8x8
        if crop_bottom > 0 {
            s.put(1, 1);
            s.ue(0);
            s.ue(0);
            s.ue(0);
            s.ue(crop_bottom);
        } else {
            s.put(0, 1);
        }
        s.put(0, 1); // vui
        s.bytes()
    }

    #[test]
    fn sps_size_reads_width_height_and_cropping() {
        assert_eq!(sps_size(&sps(66, 1280, 720, 0)), Some((1280, 720)));
        // 1080 não é múltiplo de 16: 1088 com 8 pixels recortados (4 unidades de 2).
        assert_eq!(sps_size(&sps(66, 1920, 1088, 4)), Some((1920, 1080)));
        assert_eq!(sps_size(&sps(100, 2560, 1440, 0)), Some((2560, 1440)));
        assert_eq!(sps_size(&[0x67, 0x42]), None);
    }

    #[test]
    fn annex_b_is_split_into_nals_with_both_start_code_sizes() {
        let data = [0, 0, 0, 1, 0x67, 1, 2, 0, 0, 1, 0x68, 3, 0, 0, 0, 1, 0x65, 9, 9, 9];
        let nals = nal_units(&data);
        assert_eq!(nals, vec![&[0x67, 1, 2][..], &[0x68, 3][..], &[0x65, 9, 9, 9][..]]);
        assert!(is_keyframe(&nals));
        assert!(!is_keyframe(&nal_units(&[0, 0, 0, 1, 0x41, 1, 2])));
        // Sem código de início: nada.
        assert!(nal_units(&[1, 2, 3, 4]).is_empty());
    }

    #[test]
    fn length_prefixed_samples_drop_parameter_sets_and_delimiters() {
        let data = [0, 0, 0, 1, 0x09, 0xF0, 0, 0, 0, 1, 0x67, 1, 2, 3, 0, 0, 0, 1, 0x68, 4, 0, 0, 0, 1, 0x65, 7, 7];
        let nals = nal_units(&data);
        assert_eq!(to_length_prefixed(&nals), vec![0, 0, 0, 3, 0x65, 7, 7]);
    }

    #[test]
    fn video_config_needs_sps_and_pps() {
        let s = sps(66, 1280, 720, 0);
        let mut data = vec![0, 0, 0, 1];
        data.extend_from_slice(&s);
        assert!(video_config(&nal_units(&data)).is_none());
        data.extend_from_slice(&[0, 0, 0, 1, 0x68, 0xCE, 0x3C, 0x80]);
        let cfg = video_config(&nal_units(&data)).unwrap();
        assert_eq!((cfg.width, cfg.height), (1280, 720));
        assert_eq!(cfg.pps, vec![0x68, 0xCE, 0x3C, 0x80]);
    }

    /// Lê as caixas de um nível: (tipo, corpo).
    fn boxes(mut d: &[u8]) -> Vec<(String, &[u8])> {
        let mut out = Vec::new();
        while !d.is_empty() {
            assert!(d.len() >= 8, "caixa truncada");
            let size = u32::from_be_bytes(d[..4].try_into().unwrap()) as usize;
            assert!(size >= 8 && size <= d.len(), "tamanho de caixa inválido: {size} de {}", d.len());
            out.push((String::from_utf8(d[4..8].to_vec()).unwrap(), &d[8..size]));
            d = &d[size..];
        }
        out
    }

    fn find<'a>(list: &[(String, &'a [u8])], kind: &str) -> &'a [u8] {
        list.iter().find(|(k, _)| k == kind).unwrap_or_else(|| panic!("falta a caixa {kind}")).1
    }

    fn config() -> VideoConfig {
        VideoConfig { sps: sps(66, 1920, 1088, 4), pps: vec![0x68, 0xCE, 0x3C, 0x80], width: 1920, height: 1080 }
    }

    #[test]
    fn init_segment_has_a_well_formed_tree_with_both_tracks() {
        let init = init_segment(&config(), Some(&AAC_LC_48K_STEREO_ASC));
        let top = boxes(&init);
        assert_eq!(top.iter().map(|b| b.0.as_str()).collect::<Vec<_>>(), ["ftyp", "moov"]);
        let moov = boxes(find(&top, "moov"));
        assert_eq!(moov.iter().filter(|b| b.0 == "trak").count(), 2);
        let mvex = boxes(find(&moov, "mvex"));
        assert_eq!(mvex.iter().filter(|b| b.0 == "trex").count(), 2);
        // O avcC leva o SPS e o PPS inteiros.
        let trak = boxes(moov.iter().find(|b| b.0 == "trak").unwrap().1);
        let mdia = boxes(find(&trak, "mdia"));
        let minf = boxes(find(&mdia, "minf"));
        let stbl = boxes(find(&minf, "stbl"));
        let stsd = find(&stbl, "stsd");
        let avc1 = boxes(&stsd[8..]);
        let avc1_body = find(&avc1, "avc1");
        let avcc_at = avc1_body.windows(4).position(|w| w == b"avcC").unwrap();
        let avcc = &avc1_body[avcc_at + 4..];
        assert_eq!(&avcc[..4], &[1, 0x42, 0x00, 31]);
        let sps_len = u16::from_be_bytes([avcc[6], avcc[7]]) as usize;
        assert_eq!(&avcc[8..8 + sps_len], config().sps.as_slice());
        // O esds leva o AudioSpecificConfig.
        let all = &init[..];
        let esds_at = all.windows(4).position(|w| w == b"esds").unwrap();
        assert!(all[esds_at..].windows(4).any(|w| w == [0x05, 0x02, 0x11, 0x90]));
    }

    #[test]
    fn init_segment_without_audio_has_one_track() {
        let init = init_segment(&config(), None);
        let moov = boxes(find(&boxes(&init), "moov"));
        assert_eq!(moov.iter().filter(|b| b.0 == "trak").count(), 1);
    }

    #[test]
    fn fragment_offsets_point_at_the_sample_bytes() {
        let a = [1u8, 2, 3];
        let b = [9u8; 5];
        let frag = fragment(7, VIDEO_TRACK, 123_456, &[
            Sample { data: &a, duration: 1500, sync: true },
            Sample { data: &b, duration: 1500, sync: false },
        ]);
        let top = boxes(&frag);
        assert_eq!(top.iter().map(|x| x.0.as_str()).collect::<Vec<_>>(), ["moof", "mdat"]);
        let moof = boxes(find(&top, "moof"));
        assert_eq!(u32::from_be_bytes(find(&moof, "mfhd")[4..8].try_into().unwrap()), 7);
        let traf = boxes(find(&moof, "traf"));
        assert_eq!(u32::from_be_bytes(find(&traf, "tfhd")[4..8].try_into().unwrap()), VIDEO_TRACK);
        let tfdt = find(&traf, "tfdt");
        assert_eq!(tfdt[0], 1);
        assert_eq!(u64::from_be_bytes(tfdt[4..12].try_into().unwrap()), 123_456);
        let trun = find(&traf, "trun");
        assert_eq!(u32::from_be_bytes(trun[4..8].try_into().unwrap()), 2);
        let off = i32::from_be_bytes(trun[8..12].try_into().unwrap()) as usize;
        // `data_offset` conta a partir do início do moof e cai no primeiro byte do mdat.
        assert_eq!(&frag[off..off + 3], &a);
        assert_eq!(&frag[off + 3..off + 8], &b);
        // Marcas de quadro-chave e quadro comum.
        assert_eq!(u32::from_be_bytes(trun[20..24].try_into().unwrap()), 0x0200_0000);
        assert_eq!(u32::from_be_bytes(trun[32..36].try_into().unwrap()), 0x0101_0000);
        assert_eq!(frag.len(), off + 8);
    }
}
