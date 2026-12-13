// menu de ferramentas do fotografo
use crate::{config, texto};
use std::process::Command;
use std::time::{Duration, Instant};

// ISO, OBT, FOCO, LUZ, EV, ZOOM de cada perfil
const PERFIS: [[usize; 6]; 5] = [[0; 6], [4, 11, 1, 0, 0, 0], [3, 2, 0, 0, 0, 0], [0, 0, 0, 0, 1, 2], [0, 0, 6, 0, 0, 0]];
const ITENS: [(&str, &[&str]); 12] = [
    ("Destaque de foco", &["nao", "sim"]), ("Zebra", &["nao", "sim"]), ("Histograma", &["nao", "sim"]),
    ("Filtro", &["normal", "preto e branco", "sepia", "vintage"]), ("Intervalo", &["nao", "5s", "15s", "60s"]),
    ("HDR", &["nao", "3 fotos separadas", "sim"]), ("Leitor QR", &["nao", "sim"]),
    ("Perfil", &["nenhum", "astro", "rua", "retrato", "macro"]), ("Nivel", &["nao", "sim"]), ("Rastro de luz", &["nao", "sim"]),
    ("Empilhar foco", &["nao", "sim"]), ("Marca d'agua", &["nao", "sim"]),
];

#[derive(Default)]
pub struct Extras {
    aberto: bool, v: [usize; 12], total: usize, rolagem: usize, dedo: Option<(usize, usize, bool)>, rastro: Option<Vec<u8>>, pub perfil: Option<[usize; 6]>, pub toque: Option<(usize, usize, Instant)>,
    repete: Option<Instant>, brk: Option<(usize, Instant)>, qr: String, n: u32, pico: f32,
    lote: Option<Vec<String>>, fusao: Option<std::thread::JoinHandle<()>>,
}

impl Extras {
    // toque no menu: arrastar rola, soltar sem arrastar troca o item
    pub fn clique(&mut self, x: usize, y: usize, w: usize, lin: usize) -> bool {
        if y >= lin && y < 2 * lin && x > w * 5 / 6 { self.aberto = !self.aberto; return true; }
        if !self.aberto || y < 2 * lin || y >= 9 * lin { return false; }
        self.dedo = Some((y, self.rolagem, false));
        true
    }

    pub fn segurando(&self) -> bool { self.dedo.is_some() }

    pub fn arrastar(&mut self, y: usize, lin: usize) {
        if let Some((y0, r0, moveu)) = self.dedo {
            let d = y0 as isize - y as isize;
            if moveu || d.unsigned_abs() > lin / 4 {
                self.rolagem = (r0 as isize + d).clamp(0, ((ITENS.len() - 7) * lin) as isize) as usize;
                self.dedo = Some((y0, r0, true));
            }
        }
    }

    pub fn soltar(&mut self, y: usize, lin: usize) {
        let Some((_, _, false)) = self.dedo.take() else { return };
        let i = (y.saturating_sub(2 * lin) + self.rolagem) / lin.max(1);
        if i >= ITENS.len() { return; }
        self.v[i] = (self.v[i] + 1) % ITENS[i].1.len();
        self.repete = None;
        if i == 7 { self.perfil = Some(PERFIS[self.v[7]]); }
        if i == 8 { crate::criar::nivel(self.v[8] == 1); }
    }

    // intervalo e bracketing; devolve o indice de EV a aplicar
    pub fn disparo(&mut self, foto: &mut bool) -> Option<(usize, usize)> {
        // rastro de luz: um toque comeca, outro salva
        if self.v[9] == 1 && *foto {
            *foto = false;
            match self.rastro.take() {
                None => self.rastro = Some(Vec::new()),
                Some(a) if a.len() == 720 * 960 * 3 => {
                    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
                    let pasta = config::get().pasta.clone().unwrap_or(format!("{}/storage/pictures", std::env::var("HOME").unwrap_or_default()));
                    let _ = jpeg_encoder::Encoder::new_file(format!("{pasta}/rscam-{ms}-rastro.jpg"), 95).and_then(|e| e.encode(&a, 720, 960, jpeg_encoder::ColorType::Rgb));
                }
                _ => {}
            }
        }
        let agora = Instant::now();
        if self.v[4] > 0 {
            if *foto { self.repete = if self.repete.is_some() { None } else { Some(agora) }; *foto = false; }
            if self.repete.is_some_and(|t| agora >= t) {
                *foto = true;
                self.repete = Some(agora + Duration::from_secs([0, 5, 15, 60][self.v[4]]));
            }
        }
        if (self.v[5] > 0 || self.v[10] == 1) && *foto && self.brk.is_none() {
            let pilha = self.v[10] == 1;
            self.total = if pilha { 4 } else { 3 };
            self.lote = (pilha || self.v[5] == 2).then(Vec::new);
            *foto = false;
            self.brk = Some((0, agora));
        }
        let (p, quando) = self.brk?;
        if agora < quando { return None; }
        // None = tirar foto; Some = mudar um ajuste
        const HDR: &[Option<(usize, usize)>] = &[Some((4, 5)), None, Some((4, 0)), None, Some((4, 4)), None, Some((4, 0))];
        const PILHA: &[Option<(usize, usize)>] = &[Some((2, 1)), None, Some((2, 3)), None, Some((2, 4)), None, Some((2, 5)), None, Some((2, 0))];
        let passos = if self.total == 4 { PILHA } else { HDR };
        let passo = passos[p];
        self.brk = (p + 1 < passos.len()).then(|| (p + 1, agora + Duration::from_millis(900)));
        if passo.is_none() { *foto = true; }
        passo
    }

    // filtro no preview e no video
    pub fn filtrar(&mut self, rgb: &mut [u8]) {
        if let Some(a) = self.rastro.as_mut() {
            a.resize(rgb.len(), 0);
            for (a, p) in a.iter_mut().zip(rgb.iter_mut()) { *a = (*a).max(*p); *p = *a; }
        }
        if self.v[3] == 0 { return; }
        for p in rgb.chunks_exact_mut(3) {
            let (r, g, b) = (p[0] as u32, p[1] as u32, p[2] as u32);
            let l = (r * 3 + g * 6 + b) / 10;
            let n = match self.v[3] { 1 => [l, l, l], 2 => [l * 12 / 10, l, l * 8 / 10], _ => [r * 9 / 10 + 30, g * 9 / 10 + 15, b * 7 / 10 + 25] };
            for k in 0..3 { p[k] = n[k].min(255) as u8; }
        }
    }

    // na foto o filtro gera uma copia; a original fica
    pub fn revelar(&mut self, path: &str) {
        if let Some(l) = self.lote.as_mut() {
            l.push(path.to_string());
            if l.len() == self.total {
                let pilha = self.total == 4;
                let fotos = self.lote.take().unwrap_or_default();
                self.fusao = Some(std::thread::spawn(move || if pilha { crate::criar::empilhar(fotos) } else { crate::hdr::fundir(fotos) }));
            }
            return;
        }
        let mut f = vec![];
        if self.v[3] > 0 { f.push(["", "hue=s=0", "hue=s=0,colorchannelmixer=rr=1.2:bb=0.8", "curves=preset=vintage"][self.v[3]].to_string()); }
        if self.v[11] == 1 {
            let arq = format!("{}/.config/rscam/config", std::env::var("HOME").unwrap_or_default());
            let nome = std::fs::read_to_string(arq).unwrap_or_default().lines()
                .find_map(|l| l.strip_prefix("assinatura").and_then(|r| r.trim().strip_prefix('=')).map(|r| r.trim().replace([':', '\'', ',', '\\', '%'], "")))
                .unwrap_or("rscam".into());
            f.push(format!("drawtext=fontfile=/system/fonts/Roboto-Regular.ttf:text='{nome}':fontsize=h/40:fontcolor=white@0.8:x=w-tw-h/40:y=h-th-h/40"));
        }
        if f.is_empty() { return; }
        let saida = path.replace(".jpg", "-editada.jpg");
        let _ = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-y", "-i", path, "-vf", &f.join(","), "-q:v", "2", &saida]).spawn();
    }

    pub fn ler_qr(&mut self, rgb: &[u8]) {
        self.n += 1;
        if self.v[6] == 0 { self.qr.clear(); return; }
        if self.n % 10 != 0 { return; }
        let mut img = rqrr::PreparedImage::prepare_from_greyscale(720, 960, |x, y| rgb[(y * 720 + x) * 3 + 1]);
        for g in img.detect_grids() {
            if let Ok((_, t)) = g.decode() {
                if t != self.qr { let _ = Command::new("termux-clipboard-set").arg(&t).spawn(); println!("QR: {t}"); self.qr = t; }
            }
        }
    }

    pub fn desenhar(&mut self, tela: &mut [u8], w: usize, h: usize, fonte: &[fontdue::Font; 2], [ox, oy, pw, ph]: [usize; 4]) {
        let c = config::get();
        let (lin, px) = (h / 14, (h as f32 / 32.0).min(w as f32 / 24.0));
        let luz = |t: &[u8], x: usize, y: usize| t[(y * w + x) * 4 + 1] as i32;
        let (mut hist, mut nitidez) = ([0u32; 64], 0u64);
        for y in oy..oy + ph.saturating_sub(1) {
            for x in ox..ox + pw.saturating_sub(1) {
                let l = luz(tela, x, y);
                let borda = (l - luz(tela, x + 1, y)).abs() + (l - luz(tela, x, y + 1)).abs();
                hist[l as usize / 4] += 1;
                nitidez += borda as u64;
                let o = (y * w + x) * 4;
                if self.v[0] == 1 && borda > 28 { tela[o..o + 3].copy_from_slice(&c.destaque); }
                if self.v[1] == 1 && l > 240 && (x + y) % 8 < 4 { tela[o..o + 3].fill(0); }
            }
        }
        // indicador de foco: nitidez atual comparada com a melhor recente
        let atual = nitidez as f32 / (pw * ph).max(1) as f32;
        self.pico = (self.pico * 0.99).max(atual).max(0.1);
        let cheio = pw / 2 * ((atual / self.pico * 100.0) as usize).min(100) / 100;
        for y in oy + ph.saturating_sub(10)..oy + ph.saturating_sub(4) {
            for x in 0..cheio { tela[(y * w + ox + pw / 4 + x) * 4..][..3].copy_from_slice(&c.destaque); }
        }
        if let Some((x, y, t)) = self.toque {
            if t.elapsed() < Duration::from_secs(2) {
                let r = lin / 2;
                for d in 0..2 * r {
                    for (a, b) in [(x + d, y), (x + d, y + 2 * r), (x, y + d), (x + 2 * r, y + d)] {
                        let (a, b) = (a.saturating_sub(r), b.saturating_sub(r));
                        if a < w && b < h { tela[(b * w + a) * 4..][..3].copy_from_slice(&c.destaque); }
                    }
                }
            }
        }
        if self.v[2] == 1 {
            let max = hist.iter().max().copied().unwrap_or(1).max(1) as usize;
            for (i, &q) in hist.iter().enumerate() {
                for y in 0..q as usize * lin * 2 / max {
                    let (x, y) = (ox + 4 + i * 2, (oy + ph).saturating_sub(14 + y));
                    if x + 1 < w { tela[(y * w + x) * 4..][..3].copy_from_slice(&c.texto); }
                }
            }
        }
        if self.v[8] == 1 {
            let a = crate::criar::ANGULO.load(std::sync::atomic::Ordering::Relaxed) as f32 / 10.0;
            let cor = if a.abs() < 1.5 { c.destaque } else { c.texto };
            for d in -(pw as isize / 4)..pw as isize / 4 {
                let x = (ox + pw / 2) as isize + d;
                let y = (oy + ph / 2) as isize + (d as f32 * a.to_radians().tan()) as isize;
                if x >= 0 && y >= 0 && (x as usize) < w && (y as usize) < h - 1 {
                    for k in 0..2 { tela[((y as usize + k) * w + x as usize) * 4..][..3].copy_from_slice(&cor); }
                }
            }
        }
        if self.rastro.is_some() { texto(tela, w, h, fonte, "gravando rastro", w / 2, lin * 9 / 2, px, c.perigo); }
        texto(tela, w, h, fonte, "\u{f0ad}", w * 11 / 12, lin * 3 / 2, px, if self.aberto { c.destaque } else { c.texto });
        if self.fusao.as_ref().is_some_and(|f| !f.is_finished()) { texto(tela, w, h, fonte, "montando HDR...", w / 2, h * 2 / 5, px, c.destaque); }
        if self.repete.is_some() { texto(tela, w, h, fonte, "intervalo ligado", w / 2, lin * 5 / 2, px, c.perigo); }
        if !self.qr.is_empty() {
            let curto: String = self.qr.chars().take(32).collect();
            texto(tela, w, h, fonte, &curto, w / 2, lin * 7 / 2, px * 0.8, c.destaque);
        }
        if self.aberto && 9 * lin < h {
            let (ini, fim) = (2 * lin, 9 * lin);
            let mut caixa = |x0: usize, x1: usize, y0: isize, y1: isize, cor: [u8; 3]| {
                for y in y0.max(ini as isize)..y1.min(fim as isize) {
                    for x in x0..x1.min(w) { tela[(y as usize * w + x) * 4..][..3].copy_from_slice(&cor); }
                }
            };
            caixa(0, w, ini as isize, fim as isize, c.fundo);
            for i in 0..ITENS.len() {
                let y = (ini + i * lin) as isize - self.rolagem as isize;
                caixa(w / 30, w * 29 / 30, y + 3, y + lin as isize - 3, c.botao);
            }
            let total = ITENS.len() * lin;
            let barra = (ini + self.rolagem * (fim - ini) / total) as isize;
            caixa(w - 5, w - 1, barra, barra + ((fim - ini) * (fim - ini) / total) as isize, c.destaque);
            for (i, (nome, op)) in ITENS.iter().enumerate() {
                let y = (ini + i * lin + lin / 2) as isize - self.rolagem as isize;
                if y < (ini + lin / 3) as isize || y > (fim - lin / 3) as isize { continue; }
                texto(tela, w, h, fonte, nome, w * 3 / 10, y as usize, px * 0.85, c.texto);
                texto(tela, w, h, fonte, op[self.v[i]], w * 3 / 4, y as usize, px * 0.85, if self.v[i] > 0 { c.destaque } else { c.texto });
            }
        }
    }
}
