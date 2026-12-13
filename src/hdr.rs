// fusao de exposicoes: em cada pixel pesa mais a foto que expos aquele ponto melhor
use std::process::Command;

// decodifica pelo ffmpeg (ja em pe) e devolve largura, altura e RGB
pub fn abrir(p: &str) -> Option<(u16, u16, Vec<u8>)> {
    let o = Command::new("ffmpeg").args(["-v", "error", "-nostdin", "-i", p, "-f", "image2pipe", "-c:v", "ppm", "-pix_fmt", "rgb24", "-"]).output().ok()?.stdout;
    let mut linhas = o.splitn(4, |&b| b == b'\n');
    linhas.next()?;
    let (w, h) = std::str::from_utf8(linhas.next()?).ok()?.split_once(' ')?;
    linhas.next()?;
    Some((w.parse().ok()?, h.parse().ok()?, linhas.next()?.to_vec()))
}

pub fn fundir(fotos: Vec<String>) {
    let imgs: Vec<_> = fotos.iter().filter_map(|p| abrir(p)).collect();
    if imgs.len() != 3 || imgs.iter().any(|i| i.2.len() != imgs[0].2.len()) { println!("HDR falhou"); return; }
    let mut saida = vec![0u8; imgs[0].2.len()];
    for (o, px) in saida.chunks_exact_mut(3).enumerate() {
        let (mut soma, mut total) = ([0u32; 3], 0u32);
        for (_, _, dados) in &imgs {
            let p = &dados[o * 3..o * 3 + 3];
            let l = (p[0] as i32 * 3 + p[1] as i32 * 6 + p[2] as i32) / 10;
            let meio = (128 - (l - 128).abs()).max(0) as u32;
            let peso = meio * meio + 20;
            for k in 0..3 { soma[k] += p[k] as u32 * peso; }
            total += peso;
        }
        for k in 0..3 { px[k] = (soma[k] / total) as u8; }
    }
    let nome = fotos[1].replace(".jpg", "-hdr.jpg");
    match jpeg_encoder::Encoder::new_file(&nome, 95).and_then(|e| e.encode(&saida, imgs[0].0, imgs[0].1, jpeg_encoder::ColorType::Rgb)) {
        Ok(()) => println!("HDR: {nome}"),
        Err(e) => println!("HDR falhou: {e}"),
    }
}
