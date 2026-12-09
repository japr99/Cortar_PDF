//! Bench: corta el PDF indicado y mide el tiempo total del corte.
//!
//! Uso: `cargo run --release --example bench_cut -- /ruta/al.pdf`
//! La salida se escribe en el directorio temporal.
use cortar_pdf_2027::pdf::{cut_pdf, CutMode};
use std::path::Path;

fn main() {
    let Some(arg) = std::env::args().nth(1) else {
        eprintln!("uso: cargo run --release --example bench_cut -- /ruta/al.pdf");
        std::process::exit(1);
    };
    let src = Path::new(&arg);
    if !src.exists() {
        eprintln!("no existe: {}", src.display());
        std::process::exit(1);
    }

    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("salida");
    let out = std::env::temp_dir().join(format!("{} cortado (bench).pdf", stem));
    let _ = std::fs::remove_file(&out);

    let t = std::time::Instant::now();
    let r = cut_pdf(src, &out, CutMode::Ancho, 0.0, |d, total| {
        println!("progreso {}/{}", d, total);
    });
    match r {
        Ok(path) => println!("corte: {:?} -> {}", t.elapsed(), path),
        Err(e) => {
            eprintln!("error: {}", e);
            std::process::exit(1);
        }
    }
    let tam = std::fs::metadata(&out).map(|m| m.len()).unwrap_or(0);
    println!("salida: {} bytes", tam);
}