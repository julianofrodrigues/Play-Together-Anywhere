//! (v0.6.0) De onde vem o som da transmissão.
//!
//! Até a v0.5.8 o PC mandava todo o som do sistema (WASAPI loopback). Quem conversa pelo Discord
//! enquanto transmite mandava junto a voz dos amigos, e eles se ouviam com atraso. Agora quem
//! transmite escolhe:
//!
//! - **Só o som da janela** (padrão ao transmitir uma janela): o Windows entrega só o som do
//!   processo dono da janela e dos processos filhos dele (*process loopback*, Windows 10 2004+).
//! - **Som de outro app**: o mesmo, para um app escolhido pelo nome (quando o som sai de outro
//!   processo, como em launchers e apps da Microsoft Store).
//! - **Som do PC sem alguns apps** (útil na tela inteira): tudo, menos o primeiro app da lista
//!   que estiver aberto (o Windows só exclui uma árvore de processos por captura).
//! - **Som do PC inteiro**: como antes.
//!
//! Este arquivo não depende do Windows: tipos, validação do que vem da interface e a escolha do
//! processo. A captura em si está em `audio_win.rs`.

use serde::{Deserialize, Serialize};

/// Máximo de apps na lista de exclusão.
pub const MAX_EXCLUDED_APPS: usize = 8;
/// Maior nome de executável aceito.
pub const MAX_EXE_LEN: usize = 64;

/// O que a interface pede.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum AudioChoice {
    /// Todo o som do PC (como até a v0.5.8).
    System,
    /// Só o som do app dono da janela transmitida.
    Window,
    /// Só o som de um app escolhido pelo nome do executável (`Jogo.exe`).
    App { exe: String },
    /// Todo o som, menos o do primeiro app da lista que estiver aberto.
    Exclude { apps: Vec<String> },
}

/// Nome de executável seguro: `Discord.exe`, `RetroArch.exe`. Sem caminho, sem caracteres de
/// controle, terminando em `.exe`. Devolve o nome sem espaços nas pontas.
pub fn valid_exe(name: &str) -> Option<String> {
    let n = name.trim();
    let ok = !n.is_empty()
        && n.chars().count() <= MAX_EXE_LEN
        && n.len() > 4
        && n.to_ascii_lowercase().ends_with(".exe")
        && n.chars().all(|c| c.is_alphanumeric() || " ._-()+[]&'".contains(c))
        && !n.starts_with('.')
        && !n.contains("..");
    ok.then(|| n.to_owned())
}

impl AudioChoice {
    /// Confere o pedido da interface. `window` diz se a fonte é uma janela.
    pub fn validated(self, window: bool) -> Result<AudioChoice, String> {
        match self {
            AudioChoice::System => Ok(AudioChoice::System),
            AudioChoice::Window if window => Ok(AudioChoice::Window),
            AudioChoice::Window => Err("\"Só o som da janela\" vale só ao transmitir uma janela.".into()),
            AudioChoice::App { exe } => valid_exe(&exe)
                .map(|exe| AudioChoice::App { exe })
                .ok_or_else(|| "Nome de app inválido (use o nome do executável, por exemplo Jogo.exe).".to_string()),
            AudioChoice::Exclude { apps } => {
                if apps.len() > MAX_EXCLUDED_APPS {
                    return Err(format!("A lista de apps sem som aceita no máximo {MAX_EXCLUDED_APPS} nomes."));
                }
                let mut out: Vec<String> = Vec::new();
                for a in apps {
                    let v = valid_exe(&a).ok_or_else(|| format!("Nome de app inválido na lista: {}", a.chars().take(40).collect::<String>()))?;
                    if !out.iter().any(|o| o.eq_ignore_ascii_case(&v)) {
                        out.push(v);
                    }
                }
                if out.is_empty() {
                    return Err("Escreva pelo menos um app para tirar do som (por exemplo Discord.exe).".into());
                }
                Ok(AudioChoice::Exclude { apps: out })
            }
        }
    }

    /// Escolha padrão quando a interface (de uma versão antiga) não manda nenhuma.
    pub fn default_for(window: bool) -> AudioChoice {
        if window {
            AudioChoice::Window
        } else {
            AudioChoice::System
        }
    }
}

/// Um processo em execução (de uma foto do sistema).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProcEntry {
    pub pid: u32,
    pub ppid: u32,
    pub exe: String,
}

/// Sobe de `pid` pelos pais enquanto o pai tem o mesmo executável. Apps como navegadores e o
/// Discord têm vários processos com o mesmo nome; o som sai de um filho, e a captura da árvore
/// do processo mais alto pega todos.
pub fn root_of(procs: &[ProcEntry], pid: u32) -> u32 {
    let find = |p: u32| procs.iter().find(|e| e.pid == p);
    let Some(mut cur) = find(pid) else { return pid };
    for _ in 0..64 {
        match find(cur.ppid) {
            Some(parent) if parent.pid != cur.pid && parent.exe.eq_ignore_ascii_case(&cur.exe) => cur = parent,
            _ => break,
        }
    }
    cur.pid
}

/// Processo mais alto de um app aberto, pelo nome do executável (sem diferenciar maiúsculas).
pub fn find_app(procs: &[ProcEntry], exe: &str) -> Option<u32> {
    let first = procs.iter().filter(|e| e.exe.eq_ignore_ascii_case(exe)).min_by_key(|e| e.pid)?;
    Some(root_of(procs, first.pid))
}

/// O primeiro app da lista que está aberto: (pid do processo mais alto, nome).
pub fn pick_excluded(procs: &[ProcEntry], apps: &[String]) -> Option<(u32, String)> {
    apps.iter().find_map(|a| find_app(procs, a).map(|pid| (pid, a.clone())))
}

/// Plano já resolvido para a thread do áudio.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AudioPlan {
    System,
    /// Só a árvore de processos de `pid`.
    Include { pid: u32, name: String },
    /// Tudo menos o primeiro app aberto da lista (conferido de novo a cada poucos segundos).
    Exclude { apps: Vec<String> },
    /// (v0.6.0) Sem som do PC (celular: o som vem do nativo).
    None,
}

/// Texto curto para o painel da transmissão.
pub fn plan_label(plan: &AudioPlan) -> String {
    match plan {
        AudioPlan::System => "Som do PC inteiro".into(),
        AudioPlan::Include { name, .. } => format!("Só o som de {name}"),
        AudioPlan::Exclude { apps } => format!("Som do PC sem {}", apps.join(", ")),
        AudioPlan::None => "Som do aparelho".into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn p(pid: u32, ppid: u32, exe: &str) -> ProcEntry {
        ProcEntry { pid, ppid, exe: exe.into() }
    }

    #[test]
    fn exe_names_are_validated_strictly() {
        assert_eq!(valid_exe("  Discord.exe "), Some("Discord.exe".into()));
        assert_eq!(valid_exe("Call of Duty (x64).EXE"), Some("Call of Duty (x64).EXE".into()));
        for bad in ["", ".exe", "Discord", "C:\\Apps\\Discord.exe", "../x.exe", "a/b.exe", "x\u{0}.exe", "a\nb.exe", ".hidden.exe", "a..b.exe"] {
            assert_eq!(valid_exe(bad), None, "{bad:?}");
        }
        assert_eq!(valid_exe(&format!("{}.exe", "a".repeat(MAX_EXE_LEN))), None);
    }

    #[test]
    fn choices_are_checked_against_the_source() {
        assert_eq!(AudioChoice::Window.validated(true), Ok(AudioChoice::Window));
        assert!(AudioChoice::Window.validated(false).is_err(), "só o som da janela exige uma janela");
        assert_eq!(AudioChoice::System.validated(false), Ok(AudioChoice::System));
        assert!(AudioChoice::App { exe: "..\\cmd.exe".into() }.validated(true).is_err());
        assert!(AudioChoice::Exclude { apps: vec![] }.validated(false).is_err());
        let many = (0..=MAX_EXCLUDED_APPS).map(|i| format!("a{i}.exe")).collect();
        assert!(AudioChoice::Exclude { apps: many }.validated(false).is_err());
        // Repetidos (sem diferenciar maiúsculas) viram um só.
        let ok = AudioChoice::Exclude { apps: vec!["Discord.exe".into(), "discord.EXE".into(), " TeamSpeak.exe".into()] }.validated(false);
        assert_eq!(ok, Ok(AudioChoice::Exclude { apps: vec!["Discord.exe".into(), "TeamSpeak.exe".into()] }));
        // Um nome ruim recusa a lista inteira (nada é aplicado pela metade).
        assert!(AudioChoice::Exclude { apps: vec!["Discord.exe".into(), "rm -rf".into()] }.validated(false).is_err());
        assert_eq!(AudioChoice::default_for(true), AudioChoice::Window);
        assert_eq!(AudioChoice::default_for(false), AudioChoice::System);
    }

    #[test]
    fn json_from_the_interface_is_parsed_by_kind() {
        let c: AudioChoice = serde_json::from_str(r#"{"kind":"exclude","apps":["Discord.exe"]}"#).unwrap();
        assert_eq!(c, AudioChoice::Exclude { apps: vec!["Discord.exe".into()] });
        let c: AudioChoice = serde_json::from_str(r#"{"kind":"app","exe":"Jogo.exe"}"#).unwrap();
        assert_eq!(c, AudioChoice::App { exe: "Jogo.exe".into() });
        assert!(serde_json::from_str::<AudioChoice>(r#"{"kind":"everything"}"#).is_err());
    }

    #[test]
    fn the_root_of_a_multi_process_app_is_found() {
        // explorer(1) -> Update.exe(5, já saiu) -> Discord(10) -> Discord(11) -> Discord(12)
        let procs = vec![p(1, 0, "explorer.exe"), p(10, 5, "Discord.exe"), p(11, 10, "Discord.exe"), p(12, 11, "discord.exe"), p(20, 1, "Jogo.exe")];
        assert_eq!(root_of(&procs, 12), 10);
        assert_eq!(root_of(&procs, 20), 20, "pai com outro nome não conta");
        assert_eq!(root_of(&procs, 99), 99, "processo que não está na foto");
        assert_eq!(find_app(&procs, "DISCORD.EXE"), Some(10));
        assert_eq!(find_app(&procs, "Spotify.exe"), None);
        let apps = vec!["TeamSpeak.exe".to_string(), "Discord.exe".to_string()];
        assert_eq!(pick_excluded(&procs, &apps), Some((10, "Discord.exe".into())));
        assert_eq!(pick_excluded(&procs, &["Zoom.exe".to_string()]), None);
    }

    #[test]
    fn a_parent_loop_never_hangs() {
        let procs = vec![p(1, 2, "a.exe"), p(2, 1, "a.exe")];
        let r = root_of(&procs, 1);
        assert!(r == 1 || r == 2);
    }
}
