use std::io::BufRead;
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicI32, Ordering::Relaxed};

pub static ANGULO: AtomicI32 = AtomicI32::new(0); // decimos de grau

// nivel: le o acelerometro pelo Termux:API
pub fn nivel(liga: bool) {
    if !liga { let _ = Command::new("termux-sensor").arg("-c").spawn(); return; }
    std::thread::spawn(|| {
        let Ok(mut f) = Command::new("termux-sensor").args(["-s", "accelerometer", "-d", "200"]).stdout(Stdio::piped()).spawn() else { return };
        let Some(s) = f.stdout.take() else { return };
        let mut xy: Option<Vec<f32>> = None;
        for l in std::io::BufReader::new(s).lines().map_while(Result::ok) {
            if l.contains("values") { xy = Some(vec![]); continue; }
            let Some(v) = xy.as_mut() else { continue };
            if let Ok(n) = l.trim().trim_end_matches(',').parse() { v.push(n); }
            if v.len() == 2 { ANGULO.store((v[0].atan2(v[1]).to_degrees() * 10.0) as i32, Relaxed); xy = None; }
        }
        let _ = f.wait();
    });
}

// empilhamento de foco: cada regiao vem mais da foto em que esta mais nitida
pub fn empilhar(fotos: Vec<String>) {
    const T: usize = 24;
    let imgs: Vec<_> = fotos.iter().filter_map(|p| crate::hdr::abrir(p)).collect();
    if imgs.len() != fotos.len() || imgs.iter().any(|i| i.2.len() != imgs[0].2.len()) { println!("empilhamento falhou"); return; }
    let (w, h) = (imgs[0].0 as usize, imgs[0].1 as usize);
    let (gw, gh) = (w / T + 1, h / T + 1);
    let mapas: Vec<Vec<f32>> = imgs.iter().map(|(_, _, d)| {
        let mut m = vec![1.0f32; gw * gh];
        for y in 0..h - 1 {
            for x in 0..w - 1 {
                let g = |x: usize, y: usize| d[(y * w + x) * 3 + 1] as i32;
                m[y / T * gw + x / T] += ((g(x, y) - g(x + 1, y)).abs() + (g(x, y) - g(x, y + 1)).abs()) as f32;
            }
        }
        m.iter().map(|v| (v / (T * T) as f32).powi(4) + 0.001).collect()
    }).collect();
    let mut saida = vec![0u8; w * h * 3];
    for y in 0..h {
        for x in 0..w {
            // mistura suave entre os blocos vizinhos
            let (fx, fy) = ((x as f32 / T as f32 - 0.5).max(0.0), (y as f32 / T as f32 - 0.5).max(0.0));
            let (ix, iy, dx, dy) = (fx as usize, fy as usize, fx.fract(), fy.fract());
            let (jx, jy) = ((ix + 1).min(gw - 1), (iy + 1).min(gh - 1));
            let (mut soma, mut total) = ([0f32; 3], 0f32);
            for (m, img) in mapas.iter().zip(&imgs) {
                let p = (m[iy * gw + ix] * (1.0 - dx) + m[iy * gw + jx] * dx) * (1.0 - dy) + (m[jy * gw + ix] * (1.0 - dx) + m[jy * gw + jx] * dx) * dy;
                for k in 0..3 { soma[k] += img.2[(y * w + x) * 3 + k] as f32 * p; }
                total += p;
            }
            for k in 0..3 { saida[(y * w + x) * 3 + k] = (soma[k] / total) as u8; }
        }
    }
    let nome = fotos[0].replace(".jpg", "-pilha.jpg");
    if jpeg_encoder::Encoder::new_file(&nome, 95).and_then(|e| e.encode(&saida, w as u16, h as u16, jpeg_encoder::ColorType::Rgb)).is_ok() { println!("pilha: {nome}"); }
}

// ISO, obturador e data gravados na foto
pub fn dados(p: &std::path::Path) -> String {
    let Ok(f) = std::fs::File::open(p) else { return String::new() };
    let Ok(e) = exif::Reader::new().read_from_container(&mut std::io::BufReader::new(f)) else { return String::new() };
    let c = |t| e.get_field(t, exif::In::PRIMARY).map(|v| v.display_value().to_string());
    [c(exif::Tag::PhotographicSensitivity).map(|v| format!("ISO {v}")), c(exif::Tag::ExposureTime).map(|v| format!("{v}s")), c(exif::Tag::DateTime)]
        .into_iter().flatten().collect::<Vec<_>>().join("  ")
}
