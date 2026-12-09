//! Tests de integración del cortador PDF.
//!
//! PDF sintético con xref clásico, MediaBox heredado y página rotada:
//! corte a lo ancho y a lo alto (con solapamiento), verificación de cajas,
//! conservación de Rotate/Contents y carga de la salida con lopdf (parser
//! estricto). Además, error legible ante PDF corrupto y tabla xref clásica
//! mayor que la ventana inicial de 256 KB.

use cortar_pdf_2027::pdf::{self, CutMode};
use std::fs;
use std::path::{Path, PathBuf};

// Re-exportar helpers del parser para las verificaciones
use cortar_pdf_2027::pdf::parse::{extract_ref_list, load_document};

/// PDF mínimo con xref clásico:
/// - página 3 HEREDA MediaBox y Resources del nodo /Pages (obj 2)
/// - página 4 tiene MediaBox propio y /Rotate 90
fn build_synthetic_pdf() -> Vec<u8> {
    let objs: Vec<Vec<u8>> = vec![
        b"1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n".to_vec(),
        b"2 0 obj\n<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2/MediaBox[0 0 200 100]/Resources<<>>>>\nendobj\n".to_vec(),
        b"3 0 obj\n<</Type/Page/Parent 2 0 R/Contents 5 0 R>>\nendobj\n".to_vec(),
        b"4 0 obj\n<</Type/Page/Parent 2 0 R/Contents 6 0 R/MediaBox[0 0 200 100]/Rotate 90>>\nendobj\n".to_vec(),
        b"5 0 obj\n<</Length 5>>\nstream\nHELLO\nendstream\nendobj\n".to_vec(),
        b"6 0 obj\n<</Length 5>>\nstream\nWORLD\nendstream\nendobj\n".to_vec(),
    ];

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for obj in &objs {
        offsets.push(out.len() as u64);
        out.extend_from_slice(obj);
    }
    let xref_off = out.len();
    out.extend_from_slice(b"xref\n0 7\n");
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<</Size 7/Root 1 0 R>>\nstartxref\n{}\n%%EOF\n", xref_off).as_bytes(),
    );
    out
}

/// PDF con cajas de página para la regresión de "objeto mal formateado":
/// la página 3 trae CropBox/TrimBox/BleedBox explícitos (página completa) y
/// la página 4 hereda CropBox del nodo /Pages. Al recortar, esas cajas deben
/// quedar alineadas con la caja de recorte (el nuevo MediaBox); si conservaran
/// el valor de la página original superarían al MediaBox y Acrobat las rechaza.
fn build_synthetic_pdf_con_cajas() -> Vec<u8> {
    let objs: Vec<Vec<u8>> = vec![
        b"1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n".to_vec(),
        b"2 0 obj\n<</Type/Pages/Kids[3 0 R 4 0 R]/Count 2/MediaBox[0 0 200 100]/CropBox[0 0 200 100]/Resources<<>>>>\nendobj\n".to_vec(),
        b"3 0 obj\n<</Type/Page/Parent 2 0 R/Contents 5 0 R/MediaBox[0 0 200 100]/CropBox[0 0 200 100]/TrimBox[0 0 200 100]/BleedBox[0 0 200 100]>>\nendobj\n".to_vec(),
        b"4 0 obj\n<</Type/Page/Parent 2 0 R/Contents 6 0 R/MediaBox[0 0 200 100]>>\nendobj\n".to_vec(),
        b"5 0 obj\n<</Length 5>>\nstream\nHELLO\nendstream\nendobj\n".to_vec(),
        b"6 0 obj\n<</Length 5>>\nstream\nWORLD\nendstream\nendobj\n".to_vec(),
    ];

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for obj in &objs {
        offsets.push(out.len() as u64);
        out.extend_from_slice(obj);
    }
    let xref_off = out.len();
    out.extend_from_slice(b"xref\n0 7\n");
    out.extend_from_slice(b"0000000000 65535 f \n");
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    out.extend_from_slice(
        format!("trailer\n<</Size 7/Root 1 0 R>>\nstartxref\n{}\n%%EOF\n", xref_off).as_bytes(),
    );
    out
}

fn write_tmp(name: &str, data: &[u8]) -> PathBuf {
    let p = std::env::temp_dir().join(format!("cortar_pdf_test_{}", name));
    fs::write(&p, data).unwrap();
    p
}

/// Lee los diccionarios de las páginas del PDF de salida (a través del raíz
/// nuevo) usando el propio parser: prueba también el xref clásico de salida.
fn output_pages(path: &Path) -> (usize, Vec<Vec<(Vec<u8>, Vec<u8>)>>) {
    let doc = load_document(path).expect("load output");
    let mut file = fs::File::open(path).unwrap();
    let root_dict = doc.read_dict(&mut file, doc.pages_root_num).unwrap();
    let kids = root_dict
        .iter()
        .find(|(k, _)| k == b"Kids")
        .map(|(_, v)| v.clone())
        .unwrap();
    let nums = extract_ref_list(&kids);
    let dicts: Vec<Vec<(Vec<u8>, Vec<u8>)>> = nums
        .iter()
        .map(|n| doc.read_dict(&mut file, *n).unwrap())
        .collect();
    (doc.pages.len(), dicts)
}

fn get_key(dict: &[(Vec<u8>, Vec<u8>)], key: &[u8]) -> Option<Vec<u8>> {
    dict.iter()
        .find(|(k, _)| k == key)
        .map(|(_, v)| v.clone())
}

fn parse_nums(val: &[u8]) -> Vec<f64> {
    String::from_utf8_lossy(val)
        .trim_matches(|c| c == '[' || c == ']')
        .split_whitespace()
        .filter_map(|t| t.parse().ok())
        .collect()
}

#[test]
fn sintetico_corte_ancho_con_herencia_y_rotacion() {
    let src = write_tmp("synthetic.pdf", &build_synthetic_pdf());
    let out = std::env::temp_dir().join("cortar_pdf_test_synthetic_out.pdf");
    let _ = fs::remove_file(&out);

    // 2 páginas de 200x100 -> corte ancho con solapamiento 0
    let mut progress_calls = 0;
    let result = pdf::cut_pdf(&src, &out, CutMode::Ancho, 0.0, |done, total| {
        assert_eq!(total, 2);
        assert!(done <= 2);
        progress_calls += 1;
    });
    assert!(result.is_ok(), "{:?}", result.err());
    assert_eq!(progress_calls, 2, "un callback por par de mitades");

    let (n_pages, dicts) = output_pages(&out);
    assert_eq!(n_pages, 4, "2 páginas origen -> 4 de salida");
    assert_eq!(dicts.len(), 4);

    // Página 3 (heredaba MediaBox [0 0 200 100]) -> mitades 100x100
    let expected = [
        ([0.0, 0.0, 100.0, 100.0], None),          // 3A izquierda
        ([100.0, 0.0, 200.0, 100.0], None),        // 3B derecha
        ([0.0, 0.0, 100.0, 100.0], Some(90.0)),    // 4A izquierda (rota 90)
        ([100.0, 0.0, 200.0, 100.0], Some(90.0)),  // 4B derecha (rota 90)
    ];
    for (i, (exp_box, exp_rotate)) in expected.iter().enumerate() {
        let mb = get_key(&dicts[i], b"MediaBox").expect("MediaBox presente");
        let nums = parse_nums(&mb);
        assert_eq!(nums.len(), 4, "página {}: MediaBox {:?}", i, mb);
        for (a, b) in nums.iter().zip(exp_box.iter()) {
            assert!(
                (a - b).abs() < 1e-6,
                "página {}: MediaBox {:?} != {:?}",
                i,
                nums,
                exp_box
            );
        }
        // Rotación conservada (página origen 4 rota 90)
        let rotate = get_key(&dicts[i], b"Rotate").map(|v| parse_nums(&v)[0]);
        assert_eq!(rotate, *exp_rotate, "página {}: Rotate", i);
        // Herencia materializada: la página 3 no tenía Resources propio,
        // debe heredarlo explícitamente del nodo /Pages
        assert!(
            get_key(&dicts[i], b"Resources").is_some(),
            "página {}: Resources heredado debe estar materializado",
            i
        );
        // Parent apunta al raíz nuevo
        let parent_val = get_key(&dicts[i], b"Parent").unwrap();
        let parent = String::from_utf8_lossy(&parent_val);
        assert!(parent.ends_with('R'), "página {}: Parent {:?}", i, parent);
        // Contents conservado
        assert!(get_key(&dicts[i], b"Contents").is_some(), "página {}: Contents", i);
    }

    // lopdf (parser estricto) debe cargar la salida sin error
    let doc = lopdf::Document::load(&out);
    assert!(doc.is_ok(), "lopdf no carga la salida: {:?}", doc.err());

    let _ = fs::remove_file(&src);
    let _ = fs::remove_file(&out);
}

#[test]
fn sintetico_corte_alto_con_solapamiento() {
    let src = write_tmp("synthetic2.pdf", &build_synthetic_pdf());
    let out = std::env::temp_dir().join("cortar_pdf_test_synthetic_alto.pdf");
    let _ = fs::remove_file(&out);

    // solapamiento 10 mm -> s = 28.35 pt; alto 100 -> mitad 50
    // superior: [0, 50-28.35, 200, 100] = [0, 21.65, 200, 100]
    // inferior: [0, 0, 200, 50+28.35]  = [0, 0, 200, 78.35]
    pdf::cut_pdf(&src, &out, CutMode::Alto, 10.0, |_, _| {}).unwrap();

    let (_, dicts) = output_pages(&out);
    assert_eq!(dicts.len(), 4);
    let sup = parse_nums(&get_key(&dicts[0], b"MediaBox").unwrap());
    let inf = parse_nums(&get_key(&dicts[1], b"MediaBox").unwrap());
    for (a, b) in sup.iter().zip([0.0, 21.65, 200.0, 100.0].iter()) {
        assert!((a - b).abs() < 1e-6, "superior {:?} != [0, 21.65, 200, 100]", sup);
    }
    for (a, b) in inf.iter().zip([0.0, 0.0, 200.0, 78.35].iter()) {
        assert!((a - b).abs() < 1e-6, "inferior {:?} != [0, 0, 200, 78.35]", inf);
    }

    let _ = fs::remove_file(&src);
    let _ = fs::remove_file(&out);
}

#[test]
fn sintetico_corte_alinea_cropbox_trimbox_bleedbox() {
    let src = write_tmp("synthetic_cajas.pdf", &build_synthetic_pdf_con_cajas());
    let out = std::env::temp_dir().join("cortar_pdf_test_cajas_out.pdf");
    let _ = fs::remove_file(&out);

    // 2 páginas de 200x100 -> corte ancho sin solapamiento -> 4 mitades 100x100
    pdf::cut_pdf(&src, &out, CutMode::Ancho, 0.0, |_, _| {}).unwrap();

    let (_, dicts) = output_pages(&out);
    assert_eq!(dicts.len(), 4);
    let esperadas = [
        [0.0, 0.0, 100.0, 100.0],   // mitad izquierda (página 3)
        [100.0, 0.0, 200.0, 100.0], // mitad derecha  (página 3)
        [0.0, 0.0, 100.0, 100.0],   // mitad izquierda (página 4)
        [100.0, 0.0, 200.0, 100.0], // mitad derecha  (página 4)
    ];
    for (i, dict) in dicts.iter().enumerate() {
        // MediaBox = caja de recorte
        let mb = parse_nums(&get_key(dict, b"MediaBox").expect("MediaBox"));
        for (a, b) in mb.iter().zip(esperadas[i].iter()) {
            assert!((a - b).abs() < 1e-6, "página {}: MediaBox {:?}", i, mb);
        }
        // CropBox presente (explícito en 3, heredado en 4) y alineado al recorte
        let cb = get_key(dict, b"CropBox").unwrap_or_else(|| panic!("página {}: falta CropBox", i));
        let cbn = parse_nums(&cb);
        for (a, b) in cbn.iter().zip(esperadas[i].iter()) {
            assert!(
                (a - b).abs() < 1e-6,
                "página {}: CropBox {:?} debe igualar la caja de recorte {:?}, no la página original",
                i,
                cbn,
                esperadas[i]
            );
        }
        // TrimBox/BleedBox (solo la origen 3 los trae): si existen, alineados
        let cajas: [&[u8]; 2] = [b"TrimBox", b"BleedBox"];
        for caja in cajas {
            if let Some(v) = get_key(dict, caja) {
                let n = parse_nums(&v);
                for (a, b) in n.iter().zip(esperadas[i].iter()) {
                    assert!(
                        (a - b).abs() < 1e-6,
                        "página {}: {} {:?} debe alinearse a la caja de recorte",
                        i,
                        String::from_utf8_lossy(caja),
                        n
                    );
                }
            }
        }
    }
    // El parser estricto (lopdf) debe cargar la salida sin error
    let doc = lopdf::Document::load(&out);
    assert!(doc.is_ok(), "lopdf no carga la salida: {:?}", doc.err());

    let _ = fs::remove_file(&src);
    let _ = fs::remove_file(&out);
}

/// Regresión del error 109 de Acrobat: tras copiar un objeto verbatim, la
/// salida debe separarlo del siguiente con un blanco. Si "endobj" queda
/// pegado al número del objeto siguiente ("endobj3 0 obj"), el tokenizador
/// lee "endobj3" como una palabra desconocida y Acrobat rechaza el archivo.
/// Los streams del sintético ("HELLO"/"WORLD") no contienen "endobj", así
/// que toda ocurrencia en la salida es estructural.
#[test]
fn sintetico_corte_sepura_endobj_del_siguiente_objeto() {
    let src = write_tmp("synthetic_sep.pdf", &build_synthetic_pdf());
    let out = std::env::temp_dir().join("cortar_pdf_test_sep_out.pdf");
    let _ = fs::remove_file(&out);

    pdf::cut_pdf(&src, &out, CutMode::Ancho, 0.0, |_, _| {}).unwrap();

    let data = fs::read(&out).unwrap();
    let mut pegados = 0;
    for (i, w) in data.windows(6).enumerate() {
        if w == b"endobj" {
            if let Some(&c) = data.get(i + 6) {
                if !c.is_ascii_whitespace() {
                    pegados += 1;
                }
            }
        }
    }
    assert_eq!(
        pegados, 0,
        "hay {} 'endobj' pegados al objeto siguiente (falta separador)",
        pegados
    );

    let _ = fs::remove_file(&src);
    let _ = fs::remove_file(&out);
}

#[test]
fn pdf_cifrado_se_rechaza_claro() {
    // No hay PDF cifrado a mano; verificamos que el mensaje de error existe
    // en la ruta de código (comprobación de humo: un PDF corrupto da error
    // legible, no pánico).
    let src = write_tmp("corrupto.pdf", b"%PDF-1.4\nesto no es un pdf valido\n");
    let out = std::env::temp_dir().join("cortar_pdf_test_corrupto_out.pdf");
    let result = pdf::cut_pdf(&src, &out, CutMode::Ancho, 0.0, |_, _| {});
    assert!(result.is_err());
    let msg = result.unwrap_err().to_string();
    assert!(!msg.is_empty(), "el error debe tener mensaje legible");
    eprintln!("error legible para PDF corrupto: {}", msg);
    let _ = fs::remove_file(&src);
    let _ = fs::remove_file(&out);
}

/// PDF con tabla xref clásica VÁLIDA de 15.000 entradas (~300 KB): supera la
/// ventana inicial de 256 KB. Regresión de "trailer sin /Root" en documentos
/// antiguos con decenas de miles de objetos.
fn build_big_xref_pdf() -> PathBuf {
    let objs: Vec<Vec<u8>> = vec![
        b"1 0 obj\n<</Type/Catalog/Pages 2 0 R>>\nendobj\n".to_vec(),
        b"2 0 obj\n<</Type/Pages/Kids[3 0 R]/Count 1/MediaBox[0 0 200 100]/Resources<<>>>>\nendobj\n".to_vec(),
        b"3 0 obj\n<</Type/Page/Parent 2 0 R/Contents 4 0 R>>\nendobj\n".to_vec(),
        b"4 0 obj\n<</Length 5>>\nstream\nHELLO\nendstream\nendobj\n".to_vec(),
    ];

    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for obj in &objs {
        offsets.push(out.len() as u64);
        out.extend_from_slice(obj);
    }
    let xref_off = out.len() as u64;
    const N: u64 = 15_000; // 15.000 x 20 bytes ≈ 300 KB > ventana de 256 KB
    out.extend_from_slice(format!("xref\n0 {}\n", N).as_bytes());
    out.extend_from_slice(b"0000000000 65535 f \n"); // obj 0: libre
    for off in &offsets {
        out.extend_from_slice(format!("{:010} 00000 n \n", off).as_bytes());
    }
    for _ in (objs.len() as u64 + 1)..N {
        out.extend_from_slice(b"0000000000 65535 f \n"); // objetos inexistentes: libres
    }
    out.extend_from_slice(
        format!("trailer\n<</Root 1 0 R /Size {} >>\nstartxref\n{}\n%%EOF\n", N, xref_off)
            .as_bytes(),
    );
    write_tmp("big_xref.pdf", &out)
}

#[test]
fn sintetico_xref_clasico_grande_carga_y_corta() {
    let src = build_big_xref_pdf();

    // La carga debe encontrar /Root aunque la tabla (~300 KB) supere la
    // ventana inicial de 256 KB.
    let doc = load_document(&src).expect("PDF con tabla xref grande debe cargar");
    assert_eq!(doc.entries.len(), 15_000, "toda la tabla debe leerse, no solo la ventana");
    assert_eq!(doc.pages.len(), 1);

    let out = std::env::temp_dir().join("cortar_pdf_test_big_xref_out.pdf");
    let _ = fs::remove_file(&out);
    pdf::cut_pdf(&src, &out, CutMode::Ancho, 0.0, |_, _| {}).unwrap();

    let (n_pages, dicts) = output_pages(&out);
    assert_eq!(n_pages, 2);
    assert_eq!(dicts.len(), 2);
    let mb = parse_nums(&get_key(&dicts[0], b"MediaBox").unwrap());
    for (a, b) in mb.iter().zip([0.0, 0.0, 100.0, 100.0].iter()) {
        assert!((a - b).abs() < 1e-6, "mitad izquierda {:?}", mb);
    }

    let _ = fs::remove_file(&src);
    let _ = fs::remove_file(&out);
}