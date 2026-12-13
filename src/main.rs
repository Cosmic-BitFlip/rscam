#![allow(non_snake_case)]
use std::ffi::{c_char, c_void, CStr, CString};
use std::ptr::{null, null_mut};
use std::time::Duration;
use x11rb::connection::{Connection, RequestConnection};
use x11rb::protocol::{xproto::*, Event};
use x11rb::wrapper::ConnectionExt as _;

#[link(name = "dl")]
extern "C" {
    fn dlopen(f: *const c_char, m: i32) -> P;
    fn dlsym(h: P, s: *const c_char) -> P;
}
mod video;
mod extras;
mod hdr;
mod criar;
mod config;
mod galeria;
type P = *mut c_void;
// sai sem destruir o binder enquanto as threads dele ainda rodam
extern "C" { fn _exit(c: i32) -> !; }
fn lib(n: &str) -> P {
    for p in [n.to_string(), format!("/system/lib64/{n}")] {
        let c = CString::new(p).unwrap();
        let h = unsafe { dlopen(c.as_ptr(), 2 | 0x100) };
        if !h.is_null() { return h; }
    }
    panic!("nao abriu {n}");
}
macro_rules! api {
    ($($l:ident $n:ident($($a:ty),*) -> $r:ty;)*) => {
        struct Api { $($n: unsafe extern "C" fn($($a),*) -> $r,)* }
        impl Api {
            unsafe fn load(b: P, c: P, m: P) -> Api {
                Api { $($n: {
                    let p = dlsym($l(b, c, m), concat!(stringify!($n), "\0").as_ptr() as *const c_char);
                    assert!(!p.is_null(), stringify!($n));
                    std::mem::transmute(p)
                },)* }
            }
        }
    };
}
fn bn(b: P, _: P, _: P) -> P { b }
fn cam(_: P, c: P, _: P) -> P { c }
fn med(_: P, _: P, m: P) -> P { m }

#[repr(C)] struct IdList { n: i32, ids: *const *const c_char }
#[repr(C)] struct DevCb { ctx: P, disc: extern "C" fn(P, P), err: extern "C" fn(P, P, i32) }
#[repr(C)] struct SesCb { ctx: P, a: extern "C" fn(P, P), b: extern "C" fn(P, P), c: extern "C" fn(P, P) }
extern "C" fn nada(_: P, _: P) {}
extern "C" fn err(_: P, _: P, e: i32) { println!("erro da camera: {e}"); }

api! {
    bn ABinderProcess_setThreadPoolMaxThreadCount(u32) -> bool;
    bn ABinderProcess_startThreadPool() -> ();
    cam ACameraManager_create() -> P;
    cam ACameraManager_getCameraIdList(P, *mut *mut IdList) -> i32;
    cam ACameraManager_openCamera(P, *const c_char, *const DevCb, *mut P) -> i32;
    cam ACameraDevice_createCaptureRequest(P, i32, *mut P) -> i32;
    cam ACameraOutputTarget_create(P, *mut P) -> i32;
    cam ACaptureRequest_addTarget(P, P) -> i32;
    cam ACaptureSessionOutputContainer_create(*mut P) -> i32;
    cam ACaptureSessionOutput_create(P, *mut P) -> i32;
    cam ACaptureSessionOutputContainer_add(P, P) -> i32;
    cam ACameraDevice_createCaptureSession(P, P, *const SesCb, *mut P) -> i32;
    cam ACameraCaptureSession_setRepeatingRequest(P, P, i32, *mut P, *mut i32) -> i32;
    cam ACameraCaptureSession_close(P) -> ();
    cam ACameraDevice_close(P) -> i32;
    med AImageReader_new(i32, i32, i32, i32, *mut P) -> i32;
    med AImageReader_getWindow(P, *mut P) -> i32;
    med AImageReader_acquireLatestImage(P, *mut P) -> i32;
    med AImageReader_delete(P) -> ();
    med AImage_getPlaneData(P, i32, *mut *const u8, *mut i32) -> i32;
    med AImage_getPlaneRowStride(P, i32, *mut i32) -> i32;
    med AImage_getPlanePixelStride(P, i32, *mut i32) -> i32;
    med AImage_delete(P) -> ();
    cam ACameraManager_getCameraCharacteristics(P, *const c_char, *mut P) -> i32;
    cam ACameraMetadata_getConstEntry(P, u32, *mut Entrada) -> i32;
    cam ACameraCaptureSession_capture(P, P, i32, *mut P, *mut i32) -> i32;
    cam ACaptureRequest_setEntry_u8(P, u32, u32, *const u8) -> i32;
    cam ACaptureRequest_setEntry_i32(P, u32, u32, *const i32) -> i32;
    cam ACaptureRequest_setEntry_i64(P, u32, u32, *const i64) -> i32;
    cam ACaptureRequest_setEntry_float(P, u32, u32, *const f32) -> i32;
}

const W: usize = 960;
const H: usize = 720;
struct Cam { dev: P, ses: P, reader: P, req: P, foto: P, jpg: P, aw: i32, ah: i32, zmax: f32 }
#[repr(C)] struct Entrada { tag: u32, tipo: u8, n: u32, data: *const u8 }
// le um valor das caracteristicas da camera (serve em qualquer celular)
unsafe fn ler(a: &Api, m: P, tag: u32) -> Vec<f64> {
    let mut e = Entrada { tag: 0, tipo: 0, n: 0, data: null() };
    if (a.ACameraMetadata_getConstEntry)(m, tag, &mut e) != 0 { return vec![]; }
    (0..e.n as usize).map(|i| match e.tipo {
        1 => *(e.data as *const i32).add(i) as f64,
        2 => *(e.data as *const f32).add(i) as f64,
        _ => *e.data.add(i) as f64,
    }).collect()
}

unsafe fn abrir(a: &Api, id: *const c_char, razao: f64) -> Option<Cam> {
    let mgr = (a.ACameraManager_create)();
    let dcb = Box::leak(Box::new(DevCb { ctx: null_mut(), disc: nada, err }));
    let scb = Box::leak(Box::new(SesCb { ctx: null_mut(), a: nada, b: nada, c: nada }));
    let (mut dev, mut reader, mut win) = (null_mut(), null_mut(), null_mut());
    let r = (a.ACameraManager_openCamera)(mgr, id, dcb, &mut dev);
    if r != 0 { println!("abrir camera: {r}"); return None; }
    (a.AImageReader_new)(W as i32, H as i32, 0x23, 4, &mut reader);
    (a.AImageReader_getWindow)(reader, &mut win);
    let (mut req, mut tgt, mut cont, mut out, mut ses) = (null_mut(), null_mut(), null_mut(), null_mut(), null_mut());
    (a.ACameraDevice_createCaptureRequest)(dev, 1, &mut req);
    (a.ACameraOutputTarget_create)(win, &mut tgt);
    (a.ACaptureRequest_addTarget)(req, tgt);
    (a.ACaptureSessionOutputContainer_create)(&mut cont);
    (a.ACaptureSessionOutput_create)(win, &mut out);
    (a.ACaptureSessionOutputContainer_add)(cont, out);
    let mut m = null_mut();
    (a.ACameraManager_getCameraCharacteristics)(mgr, id, &mut m);
    let (jw, jh) = ler(a, m, 0xD000A).chunks(4).filter(|c| c[0] == 256.0 && c[3] == 0.0)
        .map(|c| (c[1] as i32, c[2] as i32)).filter(|t| (t.0 as f64 / t.1 as f64 - razao).abs() < 0.02).max_by_key(|t| t.0 as i64 * t.1 as i64)?;
    let area = ler(a, m, 0xF0000);
    let (aw, ah) = (area[2] as i32, area[3] as i32);
    let zmax = ler(a, m, 0xD0004).first().map_or(1.0, |&z| z as f32);
    let gira = ler(a, m, 0xE000E).first().map_or(90, |&g| g as i32);
    println!("foto: {jw}x{jh}");
    let (mut jpg, mut jwin, mut jtgt, mut jout, mut foto) = (null_mut(), null_mut(), null_mut(), null_mut(), null_mut());
    (a.AImageReader_new)(jw, jh, 0x100, 2, &mut jpg);
    (a.AImageReader_getWindow)(jpg, &mut jwin);
    (a.ACameraDevice_createCaptureRequest)(dev, 2, &mut foto);
    (a.ACameraOutputTarget_create)(jwin, &mut jtgt);
    (a.ACaptureRequest_addTarget)(foto, jtgt);
    (a.ACaptureSessionOutput_create)(jwin, &mut jout);
    (a.ACaptureSessionOutputContainer_add)(cont, jout);
    (a.ACaptureRequest_setEntry_i32)(foto, 0x70003, 1, &gira);
    (a.ACaptureRequest_setEntry_u8)(foto, 0x70004, 1, &97);
    let r = (a.ACameraDevice_createCaptureSession)(dev, cont, scb, &mut ses);
    if r != 0 { println!("sessao: {r}"); return None; }
    (a.ACameraCaptureSession_setRepeatingRequest)(ses, null_mut(), 1, &mut req, null_mut());
    Some(Cam { dev, ses, reader, req, foto, jpg, aw, ah, zmax })
}

const NOMES: [&str; 6] = ["ISO", "OBT", "FOCO", "LUZ", "EV", "ZOOM"];
const OPC: [&[&str]; 6] = [
    &["auto", "100", "200", "400", "800", "1600", "3200"],
    &["auto", "1/1000", "1/500", "1/250", "1/125", "1/60", "1/30", "1/15", "1/4", "1s", "2s", "8s", "32s"],
    &["auto", "longe", "3m", "1m", "50cm", "25cm", "10cm"],
    &["auto", "lampada", "fluor.", "sol", "nublado", "sombra"],
    &["0", "+1", "+2", "+3", "+4", "-4", "-3", "-2", "-1"],
    &["1x", "1.5x", "2x", "3x", "4x"],
];

unsafe fn ajustar(a: &Api, c: &Cam, v: &[usize; 6], luz: bool) {
    for r in [c.req, c.foto] {
    let manual = v[0] > 0 || v[1] > 0;
    (a.ACaptureRequest_setEntry_u8)(r, 0x10003, 1, &(!manual as u8));
    (a.ACaptureRequest_setEntry_u8)(r, 0x40002, 1, &(if luz { 2 } else { 0 }));
    if manual {
        let iso = [400, 100, 200, 400, 800, 1600, 3200][v[0]];
        
        let s = 1_000_000_000i64;
        let cheio = [s / 60, s / 1000, s / 500, s / 250, s / 125, s / 60, s / 30, s / 15, s / 4, s, 2 * s, 8 * s, 32 * s][v[1]];
        let t = if r == c.req { cheio.min(s / 4) } else { cheio };
        (a.ACaptureRequest_setEntry_i32)(r, 0xE0002, 1, &iso);
        (a.ACaptureRequest_setEntry_i64)(r, 0xE0000, 1, &t);
        (a.ACaptureRequest_setEntry_i64)(r, 0xE0001, 1, &t.max(33_333_333));
    }
    (a.ACaptureRequest_setEntry_u8)(r, 0x10007, 1, &(if v[2] == 0 { 4 } else { 0 }));
    if v[2] > 0 {
        let d = [0.0f32, 0.0, 0.33, 1.0, 2.0, 4.0, 10.0][v[2]];
        (a.ACaptureRequest_setEntry_float)(r, 0x80003, 1, &d);
    }
    (a.ACaptureRequest_setEntry_u8)(r, 0x1000B, 1, &[1u8, 2, 3, 5, 6, 8][v[3]]);
    let ev = [0, 1, 2, 3, 4, -4, -3, -2, -1][v[4]];
    (a.ACaptureRequest_setEntry_i32)(r, 0x10001, 1, &ev);
    let z = [1.0f32, 1.5, 2.0, 3.0, 4.0][v[5]].min(c.zmax);
    let (aw, ah) = (c.aw, c.ah);
    let (zw, zh) = ((aw as f32 / z) as i32, (ah as f32 / z) as i32);
    let crop = [(aw - zw) / 2, (ah - zh) / 2, zw, zh];
    (a.ACaptureRequest_setEntry_i32)(r, 0xD0000, 4, crop.as_ptr());
    }
    let mut req = c.req;
    (a.ACameraCaptureSession_setRepeatingRequest)(c.ses, null_mut(), 1, &mut req, null_mut());
}

// foca onde tocou: u, t vao de 0 a 1 na imagem em pe (camera traseira)
unsafe fn focar(a: &Api, c: &Cam, u: f32, t: f32, zoom: f32) {
    let (aw, ah) = (c.aw as f32, c.ah as f32);
    let (cw, ch) = (aw / zoom, ah / zoom);
    let (x, y, m) = (((aw - cw) / 2.0 + t * cw) as i32, ((ah - ch) / 2.0 + (1.0 - u) * ch) as i32, c.aw / 20);
    let area = [(x - m).max(0), (y - m).max(0), (x + m).min(c.aw - 1), (y + m).min(c.ah - 1), 1000];
    let mut req = c.req;
    for r in [c.req, c.foto] {
        (a.ACaptureRequest_setEntry_i32)(r, 0x10008, 5, area.as_ptr());
        (a.ACaptureRequest_setEntry_u8)(r, 0x10007, 1, &1);
    }
    (a.ACaptureRequest_setEntry_u8)(req, 0x10009, 1, &1);
    (a.ACameraCaptureSession_capture)(c.ses, null_mut(), 1, &mut req, null_mut());
    (a.ACaptureRequest_setEntry_u8)(req, 0x10009, 1, &0);
    (a.ACameraCaptureSession_setRepeatingRequest)(c.ses, null_mut(), 1, &mut req, null_mut());
}

fn ponto(x: usize, wi: usize, n: usize) -> usize {
    let larg = (wi * 3 / 5).max(1);
    (x.saturating_sub(wi / 5).min(larg) * (n - 1) + larg / 2) / larg
}

fn texto(tela: &mut [u8], w: usize, h: usize, fs: &[fontdue::Font; 2], s: &str, cx: usize, cy: usize, px: f32, cor: [u8; 3]) {
    let de = |c: char| if fs[0].lookup_glyph_index(c) != 0 { &fs[0] } else { &fs[1] };
    let total: f32 = s.chars().map(|c| de(c).metrics(c, px).advance_width).sum();
    let mut x = cx as f32 - total / 2.0;
    for c in s.chars() {
        let (m, bits) = de(c).rasterize(c, px);
        for j in 0..m.height {
            for i in 0..m.width {
                let tx = x as isize + m.xmin as isize + i as isize;
                let ty = cy as isize + (px * 0.35) as isize - m.ymin as isize - m.height as isize + j as isize;
                if tx < 0 || ty < 0 || tx >= w as isize || ty >= h as isize { continue; }
                let al = bits[j * m.width + i] as u32;
                let o = (ty as usize * w + tx as usize) * 4;
                for k in 0..3 { tela[o + k] = ((cor[k] as u32 * al + tela[o + k] as u32 * (255 - al)) / 255) as u8; }
            }
        }
        x += m.advance_width;
    }
}

// pega o ultimo frame e devolve RGB em pe (720x1280)
unsafe fn frame(a: &Api, c: &Cam, frontal: bool, rgb: &mut [u8]) -> bool {
    let mut img = null_mut();
    if (a.AImageReader_acquireLatestImage)(c.reader, &mut img) != 0 || img.is_null() { return false; }
    let plano = |i: i32| {
        let (mut p, mut len, mut row, mut px) = (null(), 0, 0, 0);
        (a.AImage_getPlaneData)(img, i, &mut p, &mut len);
        (a.AImage_getPlaneRowStride)(img, i, &mut row);
        (a.AImage_getPlanePixelStride)(img, i, &mut px);
        (p, row as usize, px as usize)
    };
    let (y, u, v) = (plano(0), plano(1), plano(2));
    for dy in 0..W {
        for dx in 0..H {
            let (sx, sy) = if frontal { (W - 1 - dy, dx) } else { (dy, H - 1 - dx) };
            let l = *y.0.add(sy * y.1 + sx * y.2) as i32;
            let cb = *u.0.add(sy / 2 * u.1 + sx / 2 * u.2) as i32 - 128;
            let cr = *v.0.add(sy / 2 * v.1 + sx / 2 * v.2) as i32 - 128;
            let o = (dy * H + dx) * 3;
            rgb[o] = (l + ((359 * cr) >> 8)).clamp(0, 255) as u8;
            rgb[o + 1] = (l - ((88 * cb + 183 * cr) >> 8)).clamp(0, 255) as u8;
            rgb[o + 2] = (l + ((454 * cb) >> 8)).clamp(0, 255) as u8;
        }
    }
    (a.AImage_delete)(img);
    true
}

fn disco(tela: &mut [u8], w: usize, h: usize, cx: usize, cy: usize, r: usize, cor: [u8; 3]) {
    for y in cy.saturating_sub(r)..(cy + r).min(h) {
        for x in cx.saturating_sub(r)..(cx + r).min(w) {
            let (a, b) = (x as isize - cx as isize, y as isize - cy as isize);
            if a * a + b * b <= (r * r) as isize {
                tela[(y * w + x) * 4..][..3].copy_from_slice(&cor);
            }
        }
    }
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let (b, c, m, lb) = (lib("libbinder_ndk.so"), lib("libcamera2ndk.so"), lib("libmediandk.so"), lib("libbinder.so"));
    let a = unsafe { Api::load(b, c, m) };
    let ids: Vec<*const c_char> = unsafe {
        // sem isto os frames nao chegam
        let pega = dlsym(lb, c"_ZN7android12ProcessState4selfEv".as_ptr());
        let inicia = dlsym(lb, c"_ZN7android12ProcessState15startThreadPoolEv".as_ptr());
        assert!(!pega.is_null() && !inicia.is_null(), "ProcessState");
        let pega: unsafe extern "C" fn() -> [usize; 3] = std::mem::transmute(pega);
        let inicia: unsafe extern "C" fn(usize) = std::mem::transmute(inicia);
        inicia(pega()[0]);
        (a.ABinderProcess_setThreadPoolMaxThreadCount)(4);
        (a.ABinderProcess_startThreadPool)();
        let mut l: *mut IdList = null_mut();
        (a.ACameraManager_getCameraIdList)((a.ACameraManager_create)(), &mut l);
        assert!(!l.is_null() && (*l).n > 0, "sem camera");
        (0..(*l).n as usize).map(|i| *(*l).ids.add(i)).collect()
    };
    if std::env::args().nth(1).as_deref() == Some("foto") {
        let frontal = std::env::args().nth(2).as_deref() == Some("frontal") && ids.len() > 1;
        let home = std::env::var("HOME")?;
        let pasta = config::get().pasta.clone().unwrap_or(format!("{home}/storage/pictures"));
        std::fs::create_dir_all(&pasta)?;
        unsafe {
            let c = abrir(&a, ids[frontal as usize], 4.0 / 3.0).ok_or("camera ocupada")?;
            let mut rgb = vec![0u8; W * H * 3];
            let t = std::time::Instant::now();
            while t.elapsed() < Duration::from_millis(1500) { frame(&a, &c, frontal, &mut rgb); std::thread::sleep(Duration::from_millis(30)); }
            let mut r = c.foto;
            (a.ACameraCaptureSession_capture)(c.ses, null_mut(), 1, &mut r, null_mut());
            while t.elapsed() < Duration::from_secs(8) {
                let mut img = null_mut();
                if (a.AImageReader_acquireLatestImage)(c.jpg, &mut img) == 0 && !img.is_null() {
                    let (mut p, mut n) = (null(), 0);
                    (a.AImage_getPlaneData)(img, 0, &mut p, &mut n);
                    let ms = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
                    let path = format!("{pasta}/rscam-{ms}.jpg");
                    std::fs::write(&path, std::slice::from_raw_parts(p, n as usize))?;
                    println!("{path}");
                    _exit(0);
                }
                std::thread::sleep(Duration::from_millis(30));
            }
            eprintln!("a foto nao chegou");
            _exit(1);
        }
    }
    let conf = config::get();
    let tmp = std::env::var("TMPDIR").unwrap_or("/data/data/com.termux/files/usr/tmp".into());
    let tela_x = std::env::var("DISPLAY").unwrap_or(":0".into());
    let num = tela_x.rsplit(':').next().unwrap().split('.').next().unwrap().to_string();
    let sock = std::os::unix::net::UnixStream::connect(format!("{tmp}/.X11-unix/X{num}"))?;
    let (stream, _) = x11rb::rust_connection::DefaultStream::from_unix_stream(sock)?;
    let (conn, n) = (x11rb::rust_connection::RustConnection::connect_to_stream(stream, 0)?, 0);
    let s = conn.setup().roots[n].clone();
    let (mut w, mut h) = (s.width_in_pixels, s.height_in_pixels);
    let win = conn.generate_id()?;
    let mask = EventMask::KEY_PRESS | EventMask::BUTTON_PRESS | EventMask::BUTTON1_MOTION | EventMask::BUTTON_RELEASE | EventMask::STRUCTURE_NOTIFY;
    conn.create_window(s.root_depth, win, s.root, 0, 0, w, h, 0, WindowClass::INPUT_OUTPUT, 0,
        &CreateWindowAux::new().event_mask(mask).background_pixel(s.black_pixel))?;
    conn.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, b"Camera")?;
    conn.map_window(win)?;
    let gc = conn.generate_id()?;
    conn.create_gc(gc, win, &CreateGCAux::new())?;

    println!("cameras: {:?}", ids.iter().map(|&p| unsafe { CStr::from_ptr(p) }).collect::<Vec<_>>());

    let home = std::env::var("HOME")?;
    let fotos = format!("{home}/storage/pictures");
    let pasta = if std::path::Path::new(&fotos).is_dir() { fotos } else { home };
    let pasta = conf.pasta.clone().unwrap_or(pasta);
    let _ = std::fs::create_dir_all(&pasta);
    let mut atual = 0;
    let mut camera = unsafe { abrir(&a, ids[0], [4.0 / 3.0, 16.0 / 9.0, 1.0][conf.proporcao]) };
    let mut rgb = vec![0u8; W * H * 3];
    let mut tem = false;
    let mut flash = 0;
    let mut ex = extras::Extras::default();
    let (mut noite, mut restam) = (false, 0u32);
    let cache = format!("{}/.cache/tx", std::env::var("HOME")?);
    let (mut luz, mut prop, mut ultima) = (false, conf.proporcao, String::new());
    let mut gravacao: Option<video::Video> = None;
    let (mut timer, mut fim) = (conf.temporizador, None::<std::time::Instant>);
    let abrir_fonte = |p: String| -> Result<fontdue::Font, Box<dyn std::error::Error>> { Ok(fontdue::Font::from_bytes(std::fs::read(p)?, fontdue::FontSettings::default())?) };
    let fonte = [abrir_fonte("/system/fonts/Roboto-Regular.ttf".into())?, abrir_fonte(format!("{}/share/rscam.ttf", std::env::var("PREFIX")?))?];
    let (mut v, mut sel, mut pro, mut grade) = ([0usize; 6], 0, false, conf.grade);

    loop {
        let (mut foto, mut trocar) = (false, false);
        let mut mudou = false;
        let mut ver = false;
        let (mut reabrir, mut filmar, mut sair, mut toque) = (false, false, false, None);
        while let Some(e) = conn.poll_for_event()? {
            match e {
                Event::ConfigureNotify(e) => { w = e.width; h = e.height; }
                Event::KeyPress(k) => match k.detail { 65 => foto = true, 54 => trocar = true, 24 => sair = true, _ => {} },
                Event::MotionNotify(p) if ex.segurando() => ex.arrastar(p.event_y.max(0) as usize, h as usize / 14),
                Event::ButtonRelease(p) => ex.soltar(p.event_y.max(0) as usize, h as usize / 14),
                Event::MotionNotify(p) if pro => {
                    let (x, y, wi) = (p.event_x.max(0) as usize, p.event_y as i32, w.max(1) as usize);
                    let (area, lin) = (h as i32 * 4 / 5, h as i32 / 14);
                    if y >= area - lin && y < area {
                        v[sel] = ponto(x, wi, OPC[sel].len()); mudou = true;
                    }
                }
                Event::ButtonPress(p) if (p.event_y as i32) <= h as i32 * 4 / 5 => {
                    let (x, y, wi) = (p.event_x.max(0) as usize, p.event_y.max(0) as usize, w.max(1) as usize);
                    let (area, lin) = (h as usize * 4 / 5, h as usize / 14);
                    if ex.clique(x, y, wi, lin) {} else if y < lin {
                        match x * 6 / wi {
                            0 => grade = !grade,
                            1 => { luz = !luz; mudou = true }
                            2 => timer = match timer { 0 => 3, 3 => 10, _ => 0 },
                            3 => { if gravacao.is_none() { prop = (prop + 1) % 3; reabrir = true } }
                            4 => ver = true,
                            _ => pro = !pro,
                        }
                    } else if y < 2 * lin && x < wi / 6 {
                        noite = !noite
                    } else if pro && y >= area - lin {
                        let n = OPC[sel].len();
                        if x < wi / 5 { v[sel] = (v[sel] + n - 1) % n; mudou = true }
                        else if x > wi * 4 / 5 { v[sel] = (v[sel] + 1) % n; mudou = true }
                        else { v[sel] = ponto(x, wi, n); mudou = true }
                    } else if pro && y >= area - 3 * lin && y < area - 2 * lin {
                        sel = (x * 6 / wi).min(5);
                    } else {
                        toque = Some((x, y));
                        ex.toque = Some((x, y, std::time::Instant::now()));
                    }
                }
                Event::ButtonPress(p) if p.event_y as i32 > h as i32 * 4 / 5 => {
                    let q = p.event_x as i32 * 100 / w.max(1) as i32;
                    if (27..40).contains(&q) { filmar = true; continue; }
                    let terco = p.event_x as i32 * 3 / w.max(1) as i32;
                    if terco <= 0 { trocar = true } else if terco == 1 { foto = true } else { sair = true }
                }
                _ => {}
            }
        }
        if ver && gravacao.is_none() {
            galeria::mostrar(&conn, win, gc, s.root_depth, &mut w, &mut h, &fonte, &pasta)?;
            continue;
        }
        if sair {
            if let Some(g) = gravacao.take() { g.parar(); }
            unsafe { _exit(0) }
        }
        if gravacao.is_some() { trocar = false; }
        if filmar {
            match gravacao.take() {
                Some(g) => { g.parar(); }
                None => match video::Video::iniciar(&pasta, prop) { Ok(g) => gravacao = Some(g), Err(e) => println!("erro video: {e}") },
            }
        }
        if trocar || reabrir {
            if let Some(c) = camera.take() {
                unsafe {
                    (a.ACameraCaptureSession_close)(c.ses);
                    (a.ACameraDevice_close)(c.dev);
                    (a.AImageReader_delete)(c.reader);
                    (a.AImageReader_delete)(c.jpg);
                }
            }
            if trocar && ids.len() > 1 { atual = (atual + 1) % 2; }
            camera = unsafe { abrir(&a, ids[atual], [4.0 / 3.0, 16.0 / 9.0, 1.0][prop]) };
            tem = false;
        }
        if trocar || reabrir { v = [0; 6]; luz = false; restam = 0; }
        if let Some(p) = ex.perfil.take() { v = p; mudou = true }
        if let Some((k, x)) = ex.disparo(&mut foto) { v[k] = x; mudou = true }
        if mudou { if let Some(c) = &camera { unsafe { ajustar(&a, c, &v, luz) } } }
        // com temporizador, o botao inicia (ou cancela) a contagem
        if foto && timer > 0 {
            fim = if fim.is_some() { None } else { Some(std::time::Instant::now() + Duration::from_secs(timer)) };
            foto = false;
        }
        if fim.is_some_and(|f| std::time::Instant::now() >= f) { fim = None; foto = true; }
        if let Some(c) = &camera { unsafe {
            if foto && tem && restam == 0 { if noite { restam = 8; } let mut r = c.foto; (a.ACameraCaptureSession_capture)(c.ses, null_mut(), 1, &mut r, null_mut()); flash = 4; }
            let mut img = null_mut();
            if (a.AImageReader_acquireLatestImage)(c.jpg, &mut img) == 0 && !img.is_null() {
                let (mut p, mut n) = (null(), 0);
                (a.AImage_getPlaneData)(img, 0, &mut p, &mut n);
                let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis();
                let path = if restam > 0 { format!("{cache}/n{}.jpg", 8 - restam) } else { format!("{pasta}/rscam-{t}.jpg") };
                match std::fs::write(&path, std::slice::from_raw_parts(p, n as usize)) {
                    Ok(()) => { println!("salva: {path}"); ultima = path.clone(); if restam == 0 { ex.revelar(&path); } }
                    Err(e) => println!("erro foto: {e}"),
                }
                (a.AImage_delete)(img);
                if restam > 0 {
                    restam -= 1;
                    if restam > 0 {
                        let mut r = c.foto;
                        (a.ACameraCaptureSession_capture)(c.ses, null_mut(), 1, &mut r, null_mut());
                    } else {
                        // media das 8 fotos reduz o granulado
                        let _ = std::process::Command::new("ffmpeg")
                            .args(["-v", "error", "-y", "-framerate", "1", "-i"]).arg(format!("{cache}/n%d.jpg"))
                            .args(["-vf", "tmix=frames=8,select='eq(n,7)',hqdn3d=3:3:0:0", "-frames:v", "1", "-update", "1", "-q:v", "2"])
                            .arg(format!("{pasta}/rscam-{t}-noite.jpg")).spawn();
                    }
                }
            }
        } }
        let novo = match &camera { Some(c) => unsafe { frame(&a, c, atual == 1, &mut rgb) }, None => false };
        if novo { ex.filtrar(&mut rgb); ex.ler_qr(&rgb); tem = true; if let Some(g) = gravacao.as_mut() { g.quadro(&rgb); } }

        let (wu, hu) = (w.max(1) as usize, h.max(1) as usize);
        let mut tela: Vec<u8> = conf.fundo.iter().copied().chain([0]).cycle().take(wu * hu * 4).collect();
        let area = hu * 4 / 5;
        let esc = (wu as f32 / H as f32).min(area as f32 / W as f32);
        let (pw, ph) = (((H as f32 * esc) as usize).min(wu), ((W as f32 * esc) as usize).min(area));
        let (ox, oy) = ((wu - pw) / 2, (area - ph) / 2);
        if tem {
            for y in 0..ph {
                let sy = y * W / ph;
                for x in 0..pw {
                    let mut sx = x * H / pw;
                    if atual == 1 { sx = H - 1 - sx; } // espelha a frontal
                    let i = (sy * H + sx) * 3;
                    let o = ((y + oy) * wu + x + ox) * 4;
                    tela[o..o + 3].copy_from_slice(&[rgb[i + 2], rgb[i + 1], rgb[i]]);
                }
            }
        }
        // esconde o que fica fora da proporcao escolhida
        let (mx, my) = (if prop == 1 { pw / 8 } else { 0 }, if prop == 2 { ph / 8 } else { 0 });
        for y in 0..ph {
            for x in 0..pw {
                if x < mx || x >= pw - mx || y < my || y >= ph - my { tela[((oy + y) * wu + ox + x) * 4..][..3].copy_from_slice(&conf.fundo); }
            }
        }
        if let (Some((x, y)), Some(c), 0) = (toque, &camera, atual) {
            if x >= ox && x < ox + pw && y >= oy && y < oy + ph {
                let zoom = [1.0, 1.5, 2.0, 3.0, 4.0][v[5]];
                unsafe { focar(&a, c, (x - ox) as f32 / pw as f32, (y - oy) as f32 / ph as f32, zoom) }
            }
        }
        ex.desenhar(&mut tela, wu, hu, &fonte, [ox, oy, pw, ph]);
        // botoes: trocar (azul), foto (branco), sair (vermelho)
        let (cy, r) = (area + (hu - area) / 2, ((hu - area) / 3).min(wu / 12));
        disco(&mut tela, wu, hu, wu / 6, cy, r * 2 / 3, conf.botao);
        disco(&mut tela, wu, hu, wu / 2, cy, r, if flash > 0 { conf.destaque } else { conf.texto });
        disco(&mut tela, wu, hu, wu * 5 / 6, cy, r * 2 / 3, conf.perigo);
        flash = (flash as i32 - 1).max(0);
        let (lin, px) = (hu / 14, (hu as f32 / 32.0).min(wu as f32 / 24.0));
        let (branco, amarelo) = (conf.texto, conf.destaque);
        if grade {
            for t in 1..3 {
                for x in 0..pw { tela[((oy + ph * t / 3) * wu + ox + x) * 4..][..3].fill(180); }
                for y in 0..ph { tela[((oy + y) * wu + ox + pw * t / 3) * 4..][..3].fill(180); }
            }
        }
        let rotulo = if timer == 0 { "\u{f017}".to_string() } else { format!("\u{f017} {timer}s") };
        texto(&mut tela, wu, hu, &fonte, &rotulo, wu * 5 / 12, lin / 2, px, if timer > 0 { amarelo } else { branco });
        texto(&mut tela, wu, hu, &fonte, "\u{f0e7}", wu / 4, lin / 2, px, if luz { amarelo } else { branco });
        texto(&mut tela, wu, hu, &fonte, ["3:4", "9:16", "1:1"][prop], wu * 7 / 12, lin / 2, px, branco);
        texto(&mut tela, wu, hu, &fonte, "\u{f03e}", wu * 9 / 12, lin / 2, px, branco);
        let vermelho = conf.perigo;
        match &gravacao {
            Some(g) => {
                let s = g.inicio.elapsed().as_secs();
                texto(&mut tela, wu, hu, &fonte, "\u{f04d}", wu * 33 / 100, cy, px * 1.5, vermelho);
                texto(&mut tela, wu, hu, &fonte, &format!("{:02}:{:02}", s / 60, s % 60), wu / 2, lin * 3 / 2, px, vermelho);
            }
            None => texto(&mut tela, wu, hu, &fonte, "\u{f03d}", wu * 33 / 100, cy, px * 1.2, vermelho),
        }
        texto(&mut tela, wu, hu, &fonte, "\u{f186}", wu / 12, lin * 3 / 2, px, if noite { amarelo } else { branco });
        if restam > 0 { texto(&mut tela, wu, hu, &fonte, &format!("segure firme {restam}"), wu / 2, area / 2, px * 1.5, amarelo); }
        if let Some(f) = fim {
            let falta = f.saturating_duration_since(std::time::Instant::now()).as_secs() + 1;
            texto(&mut tela, wu, hu, &fonte, &falta.to_string(), wu / 2, area / 2, px * 5.0, branco);
        }
        texto(&mut tela, wu, hu, &fonte, "\u{f00a}", wu / 12, lin / 2, px, if grade { amarelo } else { branco });
        texto(&mut tela, wu, hu, &fonte, "\u{f1de}", wu * 11 / 12, lin / 2, px, if pro { amarelo } else { branco });
        texto(&mut tela, wu, hu, &fonte, "\u{f021}", wu / 6, cy, px, branco);
        texto(&mut tela, wu, hu, &fonte, "\u{f030}", wu / 2, cy, px, conf.fundo);
        texto(&mut tela, wu, hu, &fonte, "\u{f00d}", wu * 5 / 6, cy, px, branco);
        if pro {
            tela[(area - 3 * lin) * wu * 4..area * wu * 4].iter_mut().for_each(|b| *b /= 3);
            for i in 0..6 {
                texto(&mut tela, wu, hu, &fonte, NOMES[i], wu * (2 * i + 1) / 12, area - lin * 5 / 2, px * 0.7, if i == sel { amarelo } else { branco });
            }
            let (ini, larg) = (wu / 5, wu * 3 / 5);
            let meio = area - lin / 2;
            for x in ini..ini + larg { tela[(meio * wu + x) * 4..][..3].fill(200); }
            disco(&mut tela, wu, hu, ini + larg * v[sel] / (OPC[sel].len() - 1), meio, (lin / 4).max(4), amarelo);
            texto(&mut tela, wu, hu, &fonte, "\u{f068}", wu / 10, area - lin / 2, px, branco);
            texto(&mut tela, wu, hu, &fonte, OPC[sel][v[sel]], wu / 2, area - lin * 3 / 2, px, amarelo);
            texto(&mut tela, wu, hu, &fonte, "\u{f067}", wu * 9 / 10, area - lin / 2, px, branco);
        }

        let linhas = ((conn.maximum_request_bytes() - 64) / (wu * 4)).max(1);
        for (i, parte) in tela.chunks(linhas * wu * 4).enumerate() {
            conn.put_image(ImageFormat::Z_PIXMAP, win, gc, w, (parte.len() / (wu * 4)) as u16,
                0, (i * linhas) as i16, 0, s.root_depth, parte)?;
        }
        conn.flush()?;
        std::thread::sleep(Duration::from_millis(10));
    }
}
