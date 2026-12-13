// le ~/.config/rscam/config (chave = valor); cria o arquivo na primeira vez
use std::sync::OnceLock;

const PADRAO: &str = "# rscam
# temas: rose-pine, catppuccin, gruvbox, nord
tema = rose-pine

# cores avulsas por cima do tema (tire o #  do comeco)
# fundo = #191724
# botao = #26233a
# destaque = #ebbcba
# texto = #e0def4
# perigo = #eb6f92

# pasta = ~/storage/pictures
grade = nao
# temporizador: 0, 3 ou 10
temporizador = 0
# proporcao: 3:4, 9:16 ou 1:1
proporcao = 3:4
";

pub struct Conf {
    pub fundo: [u8; 3], pub botao: [u8; 3], pub destaque: [u8; 3], pub texto: [u8; 3], pub perigo: [u8; 3],
    pub pasta: Option<String>, pub grade: bool, pub temporizador: u64, pub proporcao: usize,
}

// "#rrggbb" para a ordem da tela (BGR)
fn cor(s: &str) -> Option<[u8; 3]> {
    let n = u32::from_str_radix(s.trim().strip_prefix('#')?, 16).ok()?;
    Some([n as u8, (n >> 8) as u8, (n >> 16) as u8])
}

fn ler() -> Conf {
    let home = std::env::var("HOME").unwrap_or_default();
    let arq = format!("{home}/.config/rscam/config");
    if !std::path::Path::new(&arq).exists() {
        let _ = std::fs::create_dir_all(format!("{home}/.config/rscam"));
        let _ = std::fs::write(&arq, PADRAO);
    }
    let texto = std::fs::read_to_string(&arq).unwrap_or_default();
    let pares: std::collections::HashMap<&str, &str> = texto.lines().map(str::trim)
        .filter(|l| !l.starts_with('#'))
        .filter_map(|l| l.split_once('=')).map(|(k, v)| (k.trim(), v.trim())).collect();
    let tema = match pares.get("tema").copied().unwrap_or("") {
        "catppuccin" => ["#1e1e2e", "#313244", "#cba6f7", "#cdd6f4", "#f38ba8"],
        "gruvbox" => ["#282828", "#3c3836", "#fabd2f", "#ebdbb2", "#fb4934"],
        "nord" => ["#2e3440", "#3b4252", "#88c0d0", "#eceff4", "#bf616a"],
        _ => ["#191724", "#26233a", "#ebbcba", "#e0def4", "#eb6f92"],
    };
    let c = |nome: &str, i: usize| pares.get(nome).and_then(|v| cor(v)).or_else(|| cor(tema[i])).unwrap_or_default();
    Conf {
        fundo: c("fundo", 0), botao: c("botao", 1), destaque: c("destaque", 2), texto: c("texto", 3), perigo: c("perigo", 4),
        pasta: pares.get("pasta").map(|p| match p.strip_prefix("~/") { Some(r) => format!("{home}/{r}"), None => p.to_string() }),
        grade: pares.get("grade") == Some(&"sim"),
        temporizador: pares.get("temporizador").and_then(|v| v.parse().ok()).filter(|t| [0, 3, 10].contains(t)).unwrap_or(0),
        proporcao: match pares.get("proporcao").copied() { Some("9:16") => 1, Some("1:1") => 2, _ => 0 },
    }
}

pub fn get() -> &'static Conf {
    static C: OnceLock<Conf> = OnceLock::new();
    C.get_or_init(ler)
}
