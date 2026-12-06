//! Registro de falhas do app (v0.4.3).
//!
//! Por que existe: o app já fechou sozinho em teste, sem aviso e sem rastro. No
//! build de release os `panic` encerram o processo na hora (`panic = "abort"`
//! antes da 0.4.3) e o Windows não mostra nada. Este módulo deixa um arquivo de
//! texto com o que aconteceu, para a próxima ocorrência ter causa conhecida.
//!
//! O que é registrado, em `logs/pta.log` dentro da pasta de dados do app
//! (`%APPDATA%\org.playtogetheranywhere.app\logs\`):
//!
//! - **Início e fim normal** de cada execução.
//! - **Encerramento anormal da execução anterior.** Ao iniciar, cria o arquivo
//!   `running.flag`; o fim normal o apaga. Se ele ainda existe na próxima
//!   abertura, o app anterior morreu sem passar pelo fim normal (falha nativa,
//!   processo morto, queda de energia).
//! - **Panics** (erro de programação em Rust): mensagem, arquivo e linha, nome da
//!   thread e pilha.
//! - **Falhas nativas do Windows** (acesso inválido à memória, por exemplo em
//!   driver de vídeo ou Media Foundation): código da exceção e endereço.
//! - **Eventos de transmissão** que ajudam a entender o contexto (`note`).
//!
//! O arquivo cresce no máximo até `MAX_LOG_BYTES`; passando disso, vira
//! `pta.log.old` (só uma geração antiga é mantida). Nada aqui sai do PC.

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

const MAX_LOG_BYTES: u64 = 512 * 1024;
const LOG_FILE: &str = "pta.log";
const FLAG_FILE: &str = "running.flag";

static DIR: OnceLock<PathBuf> = OnceLock::new();

/// Data e hora em UTC, `AAAA-MM-DD HH:MM:SS`, sem depender de outra biblioteca.
fn timestamp() -> String {
    let secs = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    format_utc(secs)
}

/// Converte segundos desde 1970 em data e hora (algoritmo de dias civis de H. Hinnant).
fn format_utc(secs: u64) -> String {
    let (days, rem) = ((secs / 86_400) as i64, secs % 86_400);
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02} {:02}:{:02}:{:02} UTC", rem / 3_600, rem % 3_600 / 60, rem % 60)
}

/// Acrescenta uma linha ao log. Nunca falha nem entra em pânico: um log que
/// derruba o app seria pior que não ter log.
pub fn note(kind: &str, msg: &str) {
    let Some(dir) = DIR.get() else { return };
    let line = format!("[{}] {kind}: {}\n", timestamp(), msg.replace('\n', "\n    "));
    if let Ok(mut f) = OpenOptions::new().create(true).append(true).open(dir.join(LOG_FILE)) {
        let _ = f.write_all(line.as_bytes());
    }
}

/// Liga o registro: pasta, rotação, detecção de falha anterior, panic hook e filtro nativo.
pub fn install(dir: PathBuf) {
    if fs::create_dir_all(&dir).is_err() || DIR.set(dir.clone()).is_err() {
        return;
    }
    let log = dir.join(LOG_FILE);
    if fs::metadata(&log).map(|m| m.len() > MAX_LOG_BYTES).unwrap_or(false) {
        let _ = fs::rename(&log, dir.join(format!("{LOG_FILE}.old")));
    }

    let flag = dir.join(FLAG_FILE);
    if flag.exists() {
        let since = fs::read_to_string(&flag).unwrap_or_default();
        note(
            "ATENÇÃO",
            &format!(
                "a execução anterior (iniciada em {}) não terminou normalmente: o app fechou sozinho ou o processo foi encerrado. \
                 Veja as linhas acima deste aviso para a causa, se foi um panic ou uma falha nativa.",
                since.trim()
            ),
        );
    }
    let _ = fs::write(&flag, timestamp());
    note("início", &format!("Play Together Anywhere {}", env!("CARGO_PKG_VERSION")));

    // Panic: grava e deixa o comportamento padrão continuar (mensagem no console, etc.).
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let thread = std::thread::current();
        let place = info.location().map(|l| format!("{}:{}", l.file(), l.line())).unwrap_or_else(|| "?".into());
        let what = info
            .payload()
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| info.payload().downcast_ref::<String>().cloned())
            .unwrap_or_else(|| "(sem mensagem)".into());
        let trace = std::backtrace::Backtrace::force_capture();
        note("PANIC", &format!("thread \"{}\" em {place}: {what}\n{trace}", thread.name().unwrap_or("sem nome")));
        previous(info);
    }));

    #[cfg(windows)]
    native::install();
}

/// Fim normal: apaga a marca de "em execução".
pub fn clean_exit() {
    note("fim", "encerramento normal");
    if let Some(dir) = DIR.get() {
        let _ = fs::remove_file(dir.join(FLAG_FILE));
    }
}

#[cfg(windows)]
mod native {
    use windows::Win32::System::Diagnostics::Debug::{SetUnhandledExceptionFilter, EXCEPTION_POINTERS};

    /// Chamado pelo Windows numa falha nativa que ninguém tratou. Só registra e
    /// devolve 0 (`EXCEPTION_CONTINUE_SEARCH`) para o Windows seguir o caminho
    /// normal (relatório de erro e encerramento).
    unsafe extern "system" fn on_native_crash(info: *const EXCEPTION_POINTERS) -> i32 {
        if let Some(rec) = info.as_ref().and_then(|i| i.ExceptionRecord.as_ref()) {
            let name = match rec.ExceptionCode.0 as u32 {
                0xC000_0005 => "acesso inválido à memória",
                0xC000_00FD => "estouro de pilha",
                0xC000_0409 => "falha crítica detectada (fail-fast)",
                0xC000_001D => "instrução ilegal",
                0xC000_0094 => "divisão inteira por zero",
                _ => "exceção do sistema",
            };
            super::note(
                "FALHA NATIVA",
                &format!("{name}: código 0x{:08X} no endereço 0x{:X}", rec.ExceptionCode.0 as u32, rec.ExceptionAddress as usize),
            );
        }
        0
    }

    pub fn install() {
        unsafe {
            let _ = SetUnhandledExceptionFilter(Some(on_native_crash));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn utc_formatting_matches_known_dates() {
        assert_eq!(format_utc(0), "1970-01-01 00:00:00 UTC");
        // 2024-02-29 (ano bissexto) 13:45:07.
        assert_eq!(format_utc(1_709_214_307), "2024-02-29 13:45:07 UTC");
        assert_eq!(format_utc(951_782_400), "2000-02-29 00:00:00 UTC");
    }
}
