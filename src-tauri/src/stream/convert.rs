//! Conversão de cor da captura (BGRA, 8 bits) para NV12, o formato de entrada
//! dos codificadores H.264 do Media Foundation.
//!
//! Usa a matriz BT.709 com faixa limitada (Y de 16 a 235), a mesma que o
//! codificador anuncia no fluxo. Com `scale = 2`, cada pixel de saída é a média
//! de um bloco 2x2 (usado para reduzir 4K para 1080p, por exemplo).

/// Tamanho da imagem de saída: dividida por `scale` e arredondada para número par
/// (o NV12 guarda a cor em blocos de 2x2).
pub fn output_size(src_w: u32, src_h: u32, scale: u32) -> (u32, u32) {
    let s = scale.max(1);
    ((src_w / s) & !1, (src_h / s) & !1)
}

#[inline(always)]
fn luma(r: i32, g: i32, b: i32) -> u8 {
    (((47 * r + 157 * g + 16 * b + 128) >> 8) + 16) as u8
}

#[inline(always)]
fn chroma(r: i32, g: i32, b: i32) -> (u8, u8) {
    let u = ((-26 * r - 87 * g + 113 * b + 128) >> 8) + 128;
    let v = ((112 * r - 102 * g - 10 * b + 128) >> 8) + 128;
    (u.clamp(0, 255) as u8, v.clamp(0, 255) as u8)
}

/// (v0.5.4) Abaixo deste número de pixels a conversão roda numa thread só (dividir não compensa).
pub const PARALLEL_MIN_PIXELS: usize = 640 * 360;
/// (v0.5.4) Máximo de threads da conversão. A captura e o codificador também precisam de CPU.
pub const MAX_CONVERT_THREADS: usize = 4;

/// Threads usadas para uma imagem de `pixels` pixels de saída.
pub fn convert_threads(pixels: usize) -> usize {
    if pixels < PARALLEL_MIN_PIXELS {
        return 1;
    }
    std::thread::available_parallelism().map_or(1, |n| n.get()).clamp(1, MAX_CONVERT_THREADS)
}

/// Converte `src` (BGRA, `pitch` bytes por linha) para NV12 em `out`.
/// Devolve o tamanho da imagem gerada. `out` é redimensionado conforme preciso.
///
/// (v0.5.4) Em imagens grandes, a conversão é dividida em faixas de linhas, uma por thread
/// (`convert_threads`). Em 1080p ela era o passo mais lento da captura na CPU de um notebook
/// e segurava os FPS de quem transmite.
pub fn bgra_to_nv12(src: &[u8], pitch: usize, src_w: u32, src_h: u32, scale: u32, out: &mut Vec<u8>) -> (u32, u32) {
    let (w, h) = output_size(src_w, src_h, scale.clamp(1, 2));
    bgra_to_nv12_threads(src, pitch, src_w, src_h, scale, out, convert_threads(w as usize * h as usize))
}

/// `bgra_to_nv12` com o número de threads explícito (os testes comparam 1 com várias).
pub fn bgra_to_nv12_threads(
    src: &[u8],
    pitch: usize,
    src_w: u32,
    src_h: u32,
    scale: u32,
    out: &mut Vec<u8>,
    threads: usize,
) -> (u32, u32) {
    let scale = scale.clamp(1, 2) as usize;
    let (w, h) = output_size(src_w, src_h, scale as u32);
    let (wu, hu) = (w as usize, h as usize);
    out.resize(wu * hu * 3 / 2, 0);
    if wu == 0 || hu == 0 || src.len() < pitch * (hu * scale - 1) + wu * scale * 4 {
        return (0, 0);
    }
    let (y_plane, uv_plane) = out.split_at_mut(wu * hu);
    // Faixas com número par de linhas (cada linha de cor cobre duas de luminância).
    let pairs = hu / 2;
    let threads = threads.clamp(1, pairs.max(1));
    if threads == 1 {
        convert_band(src, pitch, scale, wu, y_plane, uv_plane, 0);
        return (w, h);
    }
    let pairs_per_band = pairs.div_ceil(threads);
    std::thread::scope(|s| {
        let bands = y_plane.chunks_mut(pairs_per_band * 2 * wu).zip(uv_plane.chunks_mut(pairs_per_band * wu));
        for (i, (y_rows, uv_rows)) in bands.enumerate() {
            s.spawn(move || convert_band(src, pitch, scale, wu, y_rows, uv_rows, i * pairs_per_band * 2));
        }
    });
    (w, h)
}

/// Converte as linhas de saída `y0 .. y0 + y_rows.len() / wu` (número par de linhas).
fn convert_band(src: &[u8], pitch: usize, scale: usize, wu: usize, y_plane: &mut [u8], uv_plane: &mut [u8], y0: usize) {
    let rows = y_plane.len() / wu;
    // Lê um pixel de saída (média 2x2 quando reduzindo).
    let px = |x: usize, y: usize| -> (i32, i32, i32) {
        if scale == 1 {
            let i = y * pitch + x * 4;
            (src[i + 2] as i32, src[i + 1] as i32, src[i] as i32)
        } else {
            let a = (2 * y) * pitch + (2 * x) * 4;
            let b = a + pitch;
            let r = src[a + 2] as i32 + src[a + 6] as i32 + src[b + 2] as i32 + src[b + 6] as i32;
            let g = src[a + 1] as i32 + src[a + 5] as i32 + src[b + 1] as i32 + src[b + 5] as i32;
            let bl = src[a] as i32 + src[a + 4] as i32 + src[b] as i32 + src[b + 4] as i32;
            ((r + 2) >> 2, (g + 2) >> 2, (bl + 2) >> 2)
        }
    };

    for y in (0..rows).step_by(2) {
        let (row0, row1) = y_plane[y * wu..(y + 2) * wu].split_at_mut(wu);
        let uv_row = &mut uv_plane[(y / 2) * wu..(y / 2 + 1) * wu];
        let sy = y0 + y;
        for x in (0..wu).step_by(2) {
            let p00 = px(x, sy);
            let p01 = px(x + 1, sy);
            let p10 = px(x, sy + 1);
            let p11 = px(x + 1, sy + 1);
            row0[x] = luma(p00.0, p00.1, p00.2);
            row0[x + 1] = luma(p01.0, p01.1, p01.2);
            row1[x] = luma(p10.0, p10.1, p10.2);
            row1[x + 1] = luma(p11.0, p11.1, p11.2);
            let r = (p00.0 + p01.0 + p10.0 + p11.0 + 2) >> 2;
            let g = (p00.1 + p01.1 + p10.1 + p11.1 + 2) >> 2;
            let b = (p00.2 + p01.2 + p10.2 + p11.2 + 2) >> 2;
            let (u, v) = chroma(r, g, b);
            uv_row[x] = u;
            uv_row[x + 1] = v;
        }
    }
}

/// (v0.4.3) `true` se a imagem NV12 é toda preta.
///
/// Usado para detectar a captura de janela que "funciona" mas só entrega
/// quadros pretos (jogo em tela cheia exclusiva). Olha só o plano de luminância
/// (Y), em ~4 mil pontos espalhados, então custa quase nada. Preto na faixa
/// limitada é Y = 16; aceita até 20 para tolerar ruído de compressão.
/// (v0.4.4) Quadro NV12 todo preto (Y = 16, cor neutra = 128), enviado no lugar da
/// imagem enquanto a janela transmitida está minimizada. O tamanho é arredondado
/// para par, como o NV12 exige.
pub fn black_nv12(w: u32, h: u32) -> (Vec<u8>, u32, u32) {
    let (w, h) = (w.max(2) & !1, h.max(2) & !1);
    let y = (w * h) as usize;
    let mut v = vec![16u8; y + y / 2];
    v[y..].fill(128);
    (v, w, h)
}

pub fn is_black_nv12(nv12: &[u8], w: u32, h: u32) -> bool {
    let n = (w as usize) * (h as usize);
    if n == 0 || nv12.len() < n {
        return false;
    }
    let step = (n / 4096).max(1);
    nv12[..n].iter().step_by(step).all(|&y| y <= 20)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn black_frame_has_nv12_size_and_is_detected_as_black() {
        let (v, w, h) = black_nv12(1921, 1081);
        assert_eq!((w, h), (1920, 1080));
        assert_eq!(v.len(), 1920 * 1080 * 3 / 2);
        assert!(is_black_nv12(&v, w, h));
        assert!(v[(w * h) as usize..].iter().all(|&c| c == 128), "cor neutra, sem tom verde");
    }

    #[test]
    fn black_detector_flags_only_all_black_frames() {
        let (w, h) = (64u32, 64u32);
        let mut img = vec![16u8; (w * h * 3 / 2) as usize];
        assert!(is_black_nv12(&img, w, h));
        // Um pixel claro em todo ponto amostrado (step = 1 aqui) tira o "preto".
        img[100] = 120;
        assert!(!is_black_nv12(&img, w, h));
        // Buffer menor que o plano Y ou vazio nunca conta como preto.
        assert!(!is_black_nv12(&img[..10], w, h));
        assert!(!is_black_nv12(&img, 0, 0));
    }

    fn solid(w: u32, h: u32, pitch: usize, bgra: [u8; 4]) -> Vec<u8> {
        let mut v = vec![0u8; pitch * h as usize];
        for y in 0..h as usize {
            for x in 0..w as usize {
                v[y * pitch + x * 4..y * pitch + x * 4 + 4].copy_from_slice(&bgra);
            }
        }
        v
    }

    #[test]
    fn sizes_are_even_and_scaled() {
        assert_eq!(output_size(1920, 1080, 1), (1920, 1080));
        assert_eq!(output_size(3840, 2160, 2), (1920, 1080));
        assert_eq!(output_size(1365, 767, 1), (1364, 766));
        assert_eq!(output_size(1365, 767, 2), (682, 382));
    }

    #[test]
    fn black_white_and_red_match_bt709_limited_range() {
        let mut out = Vec::new();
        // Pitch maior que a largura, como a GPU costuma entregar.
        let pitch = 4 * 4 + 16;
        let (w, h) = bgra_to_nv12(&solid(4, 2, pitch, [0, 0, 0, 255]), pitch, 4, 2, 1, &mut out);
        assert_eq!((w, h, out.len()), (4, 2, 12));
        assert!(out[..8].iter().all(|&y| y == 16));
        assert!(out[8..].iter().all(|&c| c == 128));

        bgra_to_nv12(&solid(4, 2, pitch, [255, 255, 255, 255]), pitch, 4, 2, 1, &mut out);
        assert!(out[..8].iter().all(|&y| y == 235));
        assert!(out[8..].iter().all(|&c| c == 128));

        bgra_to_nv12(&solid(4, 2, pitch, [0, 0, 255, 255]), pitch, 4, 2, 1, &mut out);
        // BT.709: vermelho puro -> Y ~ 63, U ~ 102, V ~ 240.
        assert!(out[..8].iter().all(|&y| (62..=64).contains(&y)), "{:?}", &out[..8]);
        assert!((101..=103).contains(&out[8]) && (239..=241).contains(&out[9]), "{:?}", &out[8..]);
    }

    #[test]
    fn downscale_averages_2x2_blocks() {
        // 4x4: metade de cima branca, de baixo preta -> 2x2 com linhas 235 e 16.
        let pitch = 16;
        let mut src = solid(4, 4, pitch, [0, 0, 0, 255]);
        src[..2 * pitch].fill(255);
        let mut out = Vec::new();
        assert_eq!(bgra_to_nv12(&src, pitch, 4, 4, 2, &mut out), (2, 2));
        assert_eq!(&out[..4], &[235, 235, 16, 16]);
    }

    /// (v0.5.4) A conversão em várias threads dá exatamente o mesmo resultado que em uma.
    #[test]
    fn parallel_conversion_matches_the_single_thread_result() {
        // Tamanhos com sobra de linhas (faixas desiguais) e pitch maior que a largura.
        for (w, h, scale) in [(640u32, 362u32, 1u32), (1366, 768, 1), (1282, 722, 2), (8, 6, 1)] {
            let pitch = w as usize * 4 + 64;
            let src: Vec<u8> = (0..pitch * h as usize).map(|i| (i * 37 % 251) as u8).collect();
            let (mut one, mut many) = (Vec::new(), Vec::new());
            let a = bgra_to_nv12_threads(&src, pitch, w, h, scale, &mut one, 1);
            for threads in [2, 3, 4, 7] {
                let b = bgra_to_nv12_threads(&src, pitch, w, h, scale, &mut many, threads);
                assert_eq!(a, b);
                assert!(one == many, "{w}x{h} escala {scale} com {threads} threads");
            }
        }
    }

    #[test]
    fn small_frames_stay_on_one_thread() {
        assert_eq!(convert_threads(320 * 240), 1);
        let big = convert_threads(1920 * 1080);
        assert!((1..=MAX_CONVERT_THREADS).contains(&big));
    }

    #[test]
    fn short_buffer_is_refused_without_panicking() {
        let mut out = Vec::new();
        assert_eq!(bgra_to_nv12(&[0u8; 10], 16, 4, 4, 1, &mut out), (0, 0));
    }
}
