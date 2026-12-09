//! Cortador PDF en streaming.
//!
//! Principio: el corte SOLO modifica el MediaBox de cada página. Todos los
//! objetos del archivo (streams de contenido, imágenes JPEG, fuentes, perfiles
//! de color, metadatos XMP, AcroForm…) se copian VERBATIM, byte a byte, de
//! disco a disco, sin parsearlos ni descomprimirlos nunca.
//!
//! Memoria: O(estructura) — el xref, los ObjStm y los diccionarios de página.
//! Constante (~mb) independientemente del tamaño del archivo. El trabajo
//! pesado es I/O de disco, no RAM.

use crate::pdf::parse::{
    self, analyze_object, load_document, serialize_dict, Error, XrefEntry, ObjSpan, PageInfo,
    PdfDocument, Result,
};
use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// Tipo de corte (idéntico a la app original: "ancho" / "alto").
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CutMode {
    /// Cortar a lo ancho: izquierda + derecha.
    Ancho,
    /// Cortar a lo alto: superior + inferior.
    Alto,
}

/// Puntos PDF por milímetro (constante de la app original).
const PUNTOS_POR_MM: f64 = 2.835;

/// Corta `input` en dos por página y guarda el resultado en `output`.
///
/// `progress` recibe (páginas_procesadas, total) tras cada par de mitades.
/// Devuelve la ruta final del archivo cortado.
pub fn cut_pdf(
    input: &Path,
    output: &Path,
    mode: CutMode,
    overlap_mm: f64,
    mut progress: impl FnMut(usize, usize),
) -> Result<String> {
    let doc = load_document(input)?;
    let n_pages = doc.pages.len();
    if n_pages == 0 {
        return Err("el PDF no tiene páginas".into());
    }

    // Números de objeto nuevos: a partir del máximo conocido.
    let mut max_num = doc.max_obj_num();
    for stm in doc.objstms.values() {
        for (num, _, _) in &stm.ordered {
            max_num = max_num.max(*num);
        }
    }
    // El /Pages raíz nuevo reutiliza el número del raíz original: así el
    // catálogo (copiado verbatim) sigue apuntando al árbol correcto sin
    // necesidad de reescribirlo.
    let pages_root = doc.pages_root_num;

    // Construir los diccionarios de página nuevos: 2 por página de origen.
    let s = overlap_mm * PUNTOS_POR_MM;
    let mut new_dicts: Vec<(u32, Vec<(Vec<u8>, Vec<u8>)>)> = Vec::with_capacity(n_pages * 2);
    let mut next_num = max_num + 1;
    for page in &doc.pages {
        // La app original usa mediabox.right/top como W/H (asume origen 0,0).
        let w = page.mediabox[2];
        let h = page.mediabox[3];
        let (box_a, box_b) = match mode {
            CutMode::Ancho => ([0.0, 0.0, w / 2.0 + s, h], [w / 2.0 - s, 0.0, w, h]),
            CutMode::Alto => ([0.0, h / 2.0 - s, w, h], [0.0, 0.0, w, h / 2.0 + s]),
        };
        for box_def in [box_a, box_b] {
            let num = next_num;
            next_num += 1;
            new_dicts.push((num, build_page_dict(page, pages_root, box_def)));
        }
    }

    // Escribir a un .part y renombrar al final (nunca dejar salida a medias).
    let part = part_path(output);
    let result = write_output(&doc, &mut new_dicts, pages_root, input, &part, &mut progress);
    match result {
        Ok(()) => {
            fs::rename(&part, output)?;
            Ok(output.display().to_string())
        }
        Err(e) => {
            let _ = fs::remove_file(&part);
            Err(e)
        }
    }
}

fn part_path(output: &Path) -> PathBuf {
    let mut s = output.as_os_str().to_os_string();
    s.push(".part");
    PathBuf::from(s)
}

/// Construye el diccionario de una página nueva: entradas de la original
/// (verbatim) + MediaBox nuevo + Parent al raíz nueva + herencia materializada.
fn build_page_dict(
    page: &PageInfo,
    parent_num: u32,
    mediabox: [f64; 4],
) -> Vec<(Vec<u8>, Vec<u8>)> {
    let mut entries: Vec<(Vec<u8>, Vec<u8>)> = Vec::with_capacity(page.dict.len() + 4);
    let mut seen_mb = false;
    let mut seen_parent = false;
    for (k, v) in &page.dict {
        if k == b"MediaBox" {
            entries.push((k.clone(), box_value(mediabox)));
            seen_mb = true;
        } else if k == b"Parent" {
            entries.push((k.clone(), format!("{} 0 R", parent_num).into_bytes()));
            seen_parent = true;
        } else if es_caja_recorte(k) {
            // CropBox/TrimBox/BleedBox deben quedar alineados con la caja de
            // recorte. Si se conservara el valor de la página original,
            // superaría al MediaBox y Acrobat daría "objeto mal formateado"
            // al procesar la página (Vista Previa lo perdona).
            entries.push((k.clone(), box_value(mediabox)));
        } else {
            entries.push((k.clone(), v.clone()));
        }
    }
    if !seen_mb {
        entries.push((b"MediaBox".to_vec(), box_value(mediabox)));
    }
    if !seen_parent {
        entries.push((b"Parent".to_vec(), format!("{} 0 R", parent_num).into_bytes()));
    }
    // Materializar claves heredadas que la página no definía explícitamente
    // (Resources, CropBox, Rotate…): el padre nuevo no las tiene.
    for (k, v) in &page.inherited {
        if !entries.iter().any(|(ek, _)| ek == k) {
            if es_caja_recorte(k) {
                entries.push((k.clone(), box_value(mediabox)));
            } else {
                entries.push((k.clone(), v.clone()));
            }
        }
    }
    entries
}

/// Claves de caja que, al recortar, han de quedar alineadas con la caja de
/// recorte (el nuevo MediaBox). El MediaBox se gestiona aparte; aquí van las
/// demás (CropBox/TrimBox/BleedBox), que si no superarían al MediaBox.
fn es_caja_recorte(k: &[u8]) -> bool {
    matches!(k, b"CropBox" | b"TrimBox" | b"BleedBox")
}

fn box_value(b: [f64; 4]) -> Vec<u8> {
    format!(
        "[{} {} {} {}]",
        fmt_num(b[0]),
        fmt_num(b[1]),
        fmt_num(b[2]),
        fmt_num(b[3])
    )
    .into_bytes()
}

/// Formatea un número PDF: entero sin decimales, si no hasta 9 decimales
/// sin ceros sobrantes (suficiente precisión: 1e-9 pt ≈ 1e-7 mm).
fn fmt_num(v: f64) -> String {
    if v == v.trunc() && v.abs() < 1e15 {
        format!("{}", v as i64)
    } else {
        let s = format!("{:.9}", v);
        let s = s.trim_end_matches('0').trim_end_matches('.');
        s.to_string()
    }
}

fn write_output(
    doc: &PdfDocument,
    new_dicts: &[(u32, Vec<(Vec<u8>, Vec<u8>)>)],
    pages_root: u32,
    input: &Path,
    part: &Path,
    progress: &mut dyn FnMut(usize, usize),
) -> Result<()> {
    let out_file = File::create(part).map_err(|e| format!("no se puede crear {}: {}", part.display(), e))?;
    let mut w = BufWriter::with_capacity(256 * 1024, out_file);
    let mut inp = File::open(input).map_err(|e| format!("no se puede abrir la entrada: {}", e))?;
    let mut offsets: BTreeMap<u32, u64> = BTreeMap::new();

    // 1. Cabecera (misma versión que el original; doc.version ya trae el %)
    //    + comentario binario.
    w.write_all(doc.version.as_bytes())?;
    w.write_all(b"\n")?;
    w.write_all(b"%\xE2\xE3\xCF\xD3\n")?;

    // 2. Copia verbatim de todos los objetos directos, salvo:
    //    - el /Pages raíz viejo (su número lo reutiliza el raíz nuevo)
    //    - los streams ObjStm (su contenido se extrae como objetos sueltos)
    let objstm_nums: BTreeSet<u32> = doc.objstms.keys().copied().collect();
    let mut copy_nums: Vec<u32> = doc
        .entries
        .iter()
        .filter(|(num, e)| {
            matches!(e, XrefEntry::Offset(_)) && **num != pages_root && !objstm_nums.contains(num)
        })
        .map(|(num, _)| *num)
        .collect();
    copy_nums.sort();

    // Un solo descriptor abierto para resolver /Length indirectos
    let mut len_reader = File::open(input)?;

    for num in &copy_nums {
        if let Some(XrefEntry::Offset(off)) = doc.entries.get(num) {
            let start = w.stream_position()?;
            copy_object_verbatim(&mut inp, &mut w, &mut len_reader, doc, *num, *off)?;
            // Separador obligatorio tras "endobj": la copia verbatim termina
            // justo en la keyword, y sin separador el número del objeto
            // siguiente queda pegado ("endobj3 0 obj"). El tokenizador lee
            // "endobj3" como una sola palabra desconocida (los dígitos no son
            // separadores) y los lectores estrictos como Acrobat rechazan el
            // documento ("error 109 / objeto mal formateado").
            w.write_all(b"\n")?;
            offsets.insert(*num, start);
        }
    }

    // 3. Objetos que vivían dentro de ObjStm: se vuelcan sueltos conservando
    //    su número (las referencias "N G R" siguen siendo válidas).
    let mut stm_nums: Vec<u32> = doc.objstms.keys().copied().collect();
    stm_nums.sort();
    for stm_num in &stm_nums {
        let stm = &doc.objstms[stm_num];
        for (num, start, len) in &stm.ordered {
            if *num == pages_root || offsets.contains_key(num) {
                continue;
            }
            let s = w.stream_position()?;
            w.write_all(format!("{} 0 obj\n", num).as_bytes())?;
            w.write_all(&stm.data[*start..*start + *len])?;
            w.write_all(b"\nendobj\n")?;
            offsets.insert(*num, s);
        }
    }

    // 4. Raíz /Pages nueva (reutilizando el número del raíz original).
    let kids: Vec<String> = new_dicts.iter().map(|(n, _)| format!("{} 0 R", n)).collect();
    let start = w.stream_position()?;
    w.write_all(format!("{} 0 obj\n", pages_root).as_bytes())?;
    w.write_all(
        format!(
            "<</Type /Pages /Kids [{}] /Count {}>>\nendobj\n",
            kids.join(" "),
            new_dicts.len()
        )
        .as_bytes(),
    )?;
    offsets.insert(pages_root, start);

    // 5. Diccionarios de página nuevos, con progreso por par de mitades.
    let total = new_dicts.len() / 2;
    for (idx, (num, dict)) in new_dicts.iter().enumerate() {
        let start = w.stream_position()?;
        w.write_all(format!("{} 0 obj\n", num).as_bytes())?;
        w.write_all(&serialize_dict(dict))?;
        w.write_all(b"\nendobj\n")?;
        offsets.insert(*num, start);
        if idx % 2 == 1 {
            progress((idx + 1) / 2, total);
        }
    }

    // 6. Tabla xref clásica (compatible con cualquier lector).
    let xref_offset = w.stream_position()?;
    let max_obj = *offsets.keys().max().unwrap_or(&0);
    w.write_all(b"xref\n")?;
    w.write_all(format!("0 {}\n", max_obj + 1).as_bytes())?;
    w.write_all(b"0000000000 65535 f \n")?;
    for num in 1..=max_obj {
        match offsets.get(&num) {
            Some(off) => w.write_all(format!("{:010} 00000 n \n", off).as_bytes())?,
            None => w.write_all(b"0000000000 65535 f \n")?,
        }
    }

    // 7. Trailer: mismo /Root (catálogo intacto), /Info e /ID del original.
    w.write_all(b"trailer\n<<\n")?;
    w.write_all(format!("/Root {} 0 R\n", doc.root_num).as_bytes())?;
    if let Some(info) = doc.info_num {
        if offsets.contains_key(&info) {
            w.write_all(format!("/Info {} 0 R\n", info).as_bytes())?;
        }
    }
    if let Some(id) = &doc.id_raw {
        w.write_all(b"/ID ")?;
        w.write_all(id.trim_ascii_bytes())?;
        w.write_all(b"\n")?;
    }
    w.write_all(format!("/Size {}\n", max_obj + 1).as_bytes())?;
    w.write_all(b">>\nstartxref\n")?;
    w.write_all(format!("{}\n%%EOF\n", xref_offset).as_bytes())?;

    w.flush()?;
    w.get_ref().sync_all()?;
    Ok(())
}

trait TrimAscii {
    fn trim_ascii_bytes(&self) -> &[u8];
}
impl TrimAscii for Vec<u8> {
    fn trim_ascii_bytes(&self) -> &[u8] {
        let start = self.iter().position(|c| !c.is_ascii_whitespace()).unwrap_or(self.len());
        let end = self
            .iter()
            .rposition(|c| !c.is_ascii_whitespace())
            .map(|p| p + 1)
            .unwrap_or(0);
        &self[start..end]
    }
}

/// Copia un objeto directo del archivo de entrada al de salida SIN interpretarlo:
/// cabecera + diccionario + keyword stream se copian de la ventana leída; los
/// datos del stream se copian en chunks de 64 KB; la cola (endstream/endobj) se
/// localiza tras los datos.
fn copy_object_verbatim(
    inp: &mut File,
    out: &mut impl Write,
    mut len_reader: &mut File,
    doc: &PdfDocument,
    num: u32,
    offset: u64,
) -> Result<()> {
    // Ventana para la estructura del objeto; crece si hiciera falta
    // (diccionarios con arrays inline grandes son raros pero legales).
    let mut window = parse::read_at(inp, offset, 64 * 1024)?;
    let mut resolve_length = |rnum: u32| -> Result<u64> {
        let entry = doc
            .entries
            .get(&rnum)
            .cloned()
            .ok_or_else(|| format!("objeto /Length {} inexistente", rnum))?;
        match entry {
            XrefEntry::Offset(o) => {
                let b = parse::read_at(&mut len_reader, o, 4096)?;
                // El objeto empieza con "N G obj"; el número está justo después.
                let pos = b
                    .windows(3)
                    .position(|w| w == b"obj")
                    .ok_or_else(|| Error::new("objeto /Length sin keyword 'obj'"))?;
                parse::first_num(&b[pos + 3..]).ok_or_else(|| Error::new("objeto /Length sin número"))
            }
            XrefEntry::InObjStm(stm_num, idx) => {
                let stm = doc
                    .objstms
                    .get(&stm_num)
                    .ok_or_else(|| Error::new("ObjStm de /Length no disponible"))?;
                let (_, start, len) = *stm
                    .ordered
                    .get(idx as usize)
                    .ok_or_else(|| Error::new("índice /Length fuera de rango"))?;
                let body = &stm.data[start..start + len];
                // Localizar "/Length" y tomar el valor que le sigue
                let pos = body
                    .windows(7)
                    .position(|w| w == b"/Length")
                    .ok_or_else(|| Error::new("objeto sin /Length en ObjStm"))?;
                parse::first_num(&body[pos + 7..])
                    .ok_or_else(|| Error::new("objeto /Length sin número"))
            }
            XrefEntry::Free => Err(Error::new("objeto /Length liberado")),
        }
    };

    let span = loop {
        match analyze_object(&window, num, &mut resolve_length) {
            Ok(sp) => break sp,
            Err(e) => {
                if window.len() >= 32 * 1024 * 1024 {
                    return Err(format!("objeto {}: {}", num, e).into());
                }
                window = parse::read_at(inp, offset, window.len() * 4)?;
            }
        }
    };

    match span {
        ObjSpan::Fits(end) => {
            out.write_all(&window[..end])?;
        }
        ObjSpan::Stream { struct_end, length } => {
            // Cabecera + diccionario + "stream" + EOL: tal cual.
            out.write_all(&window[..struct_end])?;
            // Datos del stream: crudos, en chunks (nunca se cargan enteros).
            inp.seek(SeekFrom::Start(offset + struct_end as u64))?;
            let mut remaining = length;
            let mut buf = vec![0u8; 64 * 1024];
            while remaining > 0 {
                let want = std::cmp::min(remaining, buf.len() as u64) as usize;
                let n = inp
                    .read(&mut buf[..want])
                    .map_err(|e| format!("objeto {}: error de lectura de stream: {}", num, e))?;
                if n == 0 {
                    return Err(format!("objeto {}: stream truncado en el archivo original", num).into());
                }
                out.write_all(&buf[..n])?;
                remaining -= n as u64;
            }
            // Cola: tras los datos viene "endstream" y "endobj".
            let tail_off = offset + struct_end as u64 + length;
            let mut tail = parse::read_at(inp, tail_off, 256)?;
            loop {
                if let Some(rel) = tail.windows(6).position(|w| w == b"endobj") {
                    out.write_all(&tail[..rel + 6])?;
                    return Ok(());
                }
                if tail.len() >= 64 * 1024 {
                    return Err(format!("objeto {}: 'endobj' final no encontrado", num).into());
                }
                let more = parse::read_at(inp, tail_off + tail.len() as u64, 256)?;
                if more.is_empty() {
                    return Err(format!(
                        "objeto {}: archivo terminado antes de 'endobj'",
                        num
                    )
                    .into());
                }
                tail.extend_from_slice(&more);
            }
        }
    }
    Ok(())
}