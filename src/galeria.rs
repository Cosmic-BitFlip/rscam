// galeria: o ffmpeg transforma foto ou video em pixels, o mpv so toca o som
use crate::{config::get, disco, texto};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use x11rb::connection::Connection;
use x11rb::protocol::{xproto::*, Event};


type R = Result<(), Box<dyn std::error::Error>>;

fn listar(pasta: &str) -> Vec<PathBuf> {
    let Ok(d) = std::fs::read_dir(pasta) else { return vec![] };
    let mut v: Vec<PathBuf> = d.filter_map(|e| Some(e.ok()?.path()))
        .filter(|p| p.file_name().and_then(|n| n.to_str()).is_some_and(|n| n.starts_with("txcam-") || n.starts_with("rscam-")))
        .collect();
    v.sort_by_key(|p| p.file_name().and_then(|n| n.to_str()).map(|n| n[6..].to_string()));
    v.reverse();
    v
}

fn ffmpeg(p: &Path, w: usize, h: usize, video: bool) -> Command {
    let mut c = Command::new("ffmpeg");
    c.args(["-v", "error", "-nostdin"]);
    if video { c.arg("-re"); }
    let [b, g, r] = get().fundo;
    c.arg("-i").arg(p).arg("-vf").arg(format!(
        "scale={w}:{h}:force_original_aspect_ratio=decrease,format=bgr0,pad={w}:{h}:(ow-iw)/2:(oh-ih)/2:0x{r:02x}{g:02x}{b:02x}"));
    if !video { c.args(["-frames:v", "1"]); }
    c.args(["-f", "rawvideo", "-pix_fmt", "bgr0", "-"]);
    c
}

fn enviar<C: Connection>(conn: &C, win: u32, gc: u32, depth: u8, w: usize, tela: &[u8]) -> R {
    let linhas = ((conn.maximum_request_bytes() - 64) / (w * 4)).max(1);
    for (i, parte) in tela.chunks(linhas * w * 4).enumerate() {
        conn.put_image(ImageFormat::Z_PIXMAP, win, gc, w as u16, (parte.len() / (w * 4)) as u16, 0, (i * linhas) as i16, 0, depth, parte)?;
    }
    conn.flush()?;
    Ok(())
}

pub fn mostrar<C: Connection>(conn: &C, win: u32, gc: u32, depth: u8, w: &mut u16, h: &mut u16, fonte: &[fontdue::Font; 2], pasta: &str) -> R {
    let mut arqs = listar(pasta);
    let (mut i, mut apagar, mut mudou, mut volta) = (0usize, false, true, 0u32);
    let mut tela: Vec<u8> = Vec::new();
    loop {
        let (wu, hu) = ((*w).max(1) as usize, (*h).max(10) as usize);
        let (topo, area) = (hu / 10, hu * 3 / 4);
        let video = arqs.get(i).is_some_and(|p| p.extension().is_some_and(|e| e == "mp4"));
        let cy = topo + area + (hu - topo - area) / 2;
        let (r, px) = (((hu - topo - area) / 3).min(wu / 12), (hu as f32 / 32.0).min(wu as f32 / 24.0));
        if mudou {
            tela = get().fundo.iter().copied().chain([0]).cycle().take(wu * hu * 4).collect();
            if let Some(p) = arqs.get(i) {
                let saida = ffmpeg(p, wu, area, false).output()?.stdout;
                if saida.len() == wu * area * 4 { tela[topo * wu * 4..(topo + area) * wu * 4].copy_from_slice(&saida); }
                texto(&mut tela, wu, hu, fonte, &format!("{} de {}", i + 1, arqs.len()), wu / 2, topo / 2, px, get().texto);
                if video {
                    disco(&mut tela, wu, hu, wu / 2, topo + area / 2, r * 3 / 2, get().botao);
                    texto(&mut tela, wu, hu, fonte, "\u{f04b}", wu / 2, topo + area / 2, px * 1.5, get().destaque);
                }
            } else {
                texto(&mut tela, wu, hu, fonte, "Nenhuma foto ainda", wu / 2, hu / 2, px, get().texto);
            }
            if let Some(p) = arqs.get(i) {
                let fav = p.to_string_lossy().contains("-fav.");
                texto(&mut tela, wu, hu, fonte, "\u{f005}", wu * 9 / 10, topo / 2, px * 1.2, if fav { get().destaque } else { get().botao });
                texto(&mut tela, wu, hu, fonte, &crate::criar::dados(p), wu / 2, topo + area - px as usize, px * 0.7, get().texto);
            }
            texto(&mut tela, wu, hu, fonte, "\u{f060}", wu / 10, topo / 2, px * 1.2, get().destaque);
            for (x, icone, cor) in [(1, "\u{f053}", get().texto), (3, "\u{f1f8}", get().perigo), (5, "\u{f054}", get().texto)] {
                disco(&mut tela, wu, hu, wu * x / 6, cy, r, if x == 3 && apagar { get().perigo } else { get().botao });
                texto(&mut tela, wu, hu, fonte, icone, wu * x / 6, cy, px, if x == 3 && apagar { get().texto } else { cor });
            }
            if apagar { texto(&mut tela, wu, hu, fonte, "toque de novo para apagar", wu / 2, topo + px as usize, px * 0.8, get().perigo); }
            mudou = false;
            volta = 0;
        }
        // reenvia de tempos em tempos caso a janela tenha sido coberta
        if volta % 25 == 0 { enviar(conn, win, gc, depth, wu, &tela)?; }
        volta = volta.wrapping_add(1);
        while let Some(e) = conn.poll_for_event()? {
            match e {
                Event::ConfigureNotify(e) => { mudou |= *w != e.width || *h != e.height; *w = e.width; *h = e.height; }
                Event::KeyPress(k) if k.detail == 24 => return Ok(()),
                Event::ButtonPress(b) => {
                    let (x, y) = (b.event_x.max(0) as usize, b.event_y.max(0) as usize);
                    let n = arqs.len().max(1);
                    let lixo = y > topo + area && x > wu / 3 && x < wu * 2 / 3;
                    mudou = true;
                    if y < topo && x < wu / 4 { return Ok(()); }
                    if y < topo && x > wu * 3 / 4 && i < arqs.len() {
                        let a = arqs[i].to_string_lossy().to_string();
                        if let Some((base, ext)) = a.rsplit_once('.') {
                            let novo = match base.strip_suffix("-fav") { Some(b) => format!("{b}.{ext}"), None => format!("{base}-fav.{ext}") };
                            std::fs::rename(&a, &novo)?;
                            arqs = listar(pasta);
                        }
                        apagar = false;
                        continue;
                    }
                    if lixo && apagar && i < arqs.len() {
                        std::fs::remove_file(&arqs[i])?;
                        arqs = listar(pasta);
                        i = i.min(arqs.len().saturating_sub(1));
                        apagar = false;
                        continue;
                    }
                    apagar = lixo && !arqs.is_empty();
                    if lixo { continue; }
                    if x < wu / 3 { i = (i + n - 1) % n; }
                    else if x > wu * 2 / 3 { i = (i + 1) % n; }
                    else if video && y < topo + area { tocar(conn, win, gc, depth, wu, hu, &arqs[i])?; }
                }
                _ => {}
            }
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

// toca ate acabar ou ate tocar na tela
fn tocar<C: Connection>(conn: &C, win: u32, gc: u32, depth: u8, w: usize, h: usize, p: &Path) -> R {
    let (topo, area) = (h / 10, h * 3 / 4);
    let mut video = ffmpeg(p, w, area, true).stdout(Stdio::piped()).spawn()?;
    let mut som = Command::new("mpv").args(["--no-config", "--no-video", "--really-quiet"]).arg(p).spawn().ok();
    let mut tela: Vec<u8> = get().fundo.iter().copied().chain([0]).cycle().take(w * h * 4).collect();
    if let Some(mut saida) = video.stdout.take() {
        'fim: while saida.read_exact(&mut tela[topo * w * 4..(topo + area) * w * 4]).is_ok() {
            enviar(conn, win, gc, depth, w, &tela)?;
            while let Some(e) = conn.poll_for_event()? {
                if matches!(e, Event::ButtonPress(_)) { break 'fim; }
            }
        }
    }
    let _ = video.kill();
    let _ = video.wait();
    if let Some(s) = som.as_mut() { let _ = s.kill(); let _ = s.wait(); }
    Ok(())
}
