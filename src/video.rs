// video: quadros vao pro ffmpeg, o mic grava em paralelo e no fim junta os dois
use crate::{dlsym, lib, P};
use std::io::Write;
use std::process::{Child, Command, Stdio};
use std::sync::{atomic::{AtomicBool, Ordering::SeqCst}, Arc};

pub struct Video { ff: Child, para: Arc<AtomicBool>, mic: std::thread::JoinHandle<i32>, saida: String, pub inicio: std::time::Instant }

fn mic(path: String, para: Arc<AtomicBool>) -> i32 {
    let a = lib("libaaudio.so");
    macro_rules! f { ($n:ident, $t:ty) => { let $n: $t = unsafe { std::mem::transmute(dlsym(a, concat!(stringify!($n), "\0").as_ptr().cast())) }; }; }
    f!(AAudio_createStreamBuilder, unsafe extern "C" fn(*mut P) -> i32);
    f!(AAudioStreamBuilder_setDirection, unsafe extern "C" fn(P, i32));
    f!(AAudioStreamBuilder_setChannelCount, unsafe extern "C" fn(P, i32));
    f!(AAudioStreamBuilder_setFormat, unsafe extern "C" fn(P, i32));
    f!(AAudioStreamBuilder_openStream, unsafe extern "C" fn(P, *mut P) -> i32);
    f!(AAudioStream_requestStart, unsafe extern "C" fn(P) -> i32);
    f!(AAudioStream_read, unsafe extern "C" fn(P, *mut u8, i32, i64) -> i32);
    f!(AAudioStream_getSampleRate, unsafe extern "C" fn(P) -> i32);
    f!(AAudioStream_close, unsafe extern "C" fn(P) -> i32);
    unsafe {
        let (mut b, mut s) = (std::ptr::null_mut(), std::ptr::null_mut());
        AAudio_createStreamBuilder(&mut b);
        AAudioStreamBuilder_setDirection(b, 1);
        AAudioStreamBuilder_setChannelCount(b, 1);
        AAudioStreamBuilder_setFormat(b, 1);
        if AAudioStreamBuilder_openStream(b, &mut s) != 0 { println!("mic indisponivel"); return 48000; }
        AAudioStream_requestStart(s);
        let taxa = AAudioStream_getSampleRate(s);
        let Ok(mut arq) = std::fs::File::create(path) else { return taxa };
        let mut buf = [0u8; 1920];
        while !para.load(SeqCst) {
            let n = AAudioStream_read(s, buf.as_mut_ptr(), 960, 100_000_000);
            if n < 0 { break; }
            let _ = arq.write_all(&buf[..n as usize * 2]);
        }
        AAudioStream_close(s);
        taxa
    }
}

fn tmp(n: &str) -> String { format!("{}/.cache/tx/{n}", std::env::var("HOME").unwrap_or_default()) }

impl Video {
    pub fn iniciar(pasta: &str, prop: usize) -> std::io::Result<Video> {
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_millis();
        let corte = ["crop=720:960", "crop=540:960", "crop=720:720"][prop];
        let ff = Command::new("ffmpeg")
            .args(["-v", "error", "-y", "-f", "rawvideo", "-pix_fmt", "rgb24", "-s", "720x960",
                "-use_wallclock_as_timestamps", "1", "-i", "-", "-vf", corte, "-c:v", "libx264",
                "-preset", "ultrafast", "-pix_fmt", "yuv420p", "-fps_mode", "vfr"])
            .arg(tmp("video.mp4")).stdin(Stdio::piped()).spawn()?;
        let para = Arc::new(AtomicBool::new(false));
        let p = para.clone();
        let mic = std::thread::spawn(move || mic(tmp("audio.raw"), p));
        Ok(Video { ff, para, mic, saida: format!("{pasta}/rscam-{t}.mp4"), inicio: std::time::Instant::now() })
    }
    pub fn quadro(&mut self, rgb: &[u8]) {
        if let Some(e) = self.ff.stdin.as_mut() { let _ = e.write_all(rgb); }
    }
    pub fn parar(mut self) {
        self.para.store(true, SeqCst);
        drop(self.ff.stdin.take());
        let _ = self.ff.wait();
        let taxa = self.mic.join().unwrap_or(48000).to_string();
        let ok = Command::new("ffmpeg").args(["-v", "error", "-y", "-i"]).arg(tmp("video.mp4"))
            .args(["-f", "s16le", "-ar", &taxa, "-ac", "1", "-i"]).arg(tmp("audio.raw"))
            .args(["-c:v", "copy", "-c:a", "aac", "-shortest"]).arg(&self.saida).status();
        match ok { Ok(s) if s.success() => println!("video: {}", self.saida), _ => println!("erro ao juntar audio e video") }
    }
}
