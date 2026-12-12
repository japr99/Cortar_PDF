# Cortar PDF 2027

## Aplicación para Artes Gráficas

Aplicación de escritorio en **Rust** (egui/eframe) que corta las páginas de
un PDF por la mitad —a lo ancho o a lo alto—, con solapamiento opcional, sin
modificar el contenido del documento.

## Qué hace

1. **Seleccionar PDF**: la app muestra el *Tamaño Original* en mm y el
   *Total de páginas*.
2. **Solapamiento en mm** (opcional): campo de 2 dígitos; la ventana muestra
   en vivo el *Tamaño con Solapamiento* resultante.
3. Elige el modo: **Cortar a lo ancho** (izquierda + derecha) o
   **Cortar a lo alto** (superior + inferior).
4. **Ejecutar**: verás el progreso (`Procesando página: i/N`) y, al acabar,
   una tarjeta con el resultado (`Proceso finalizado · Guardado en: …`).
5. El resultado se guarda en el **Escritorio** como `<nombre> cortado.pdf`;
   el PDF original no se toca.

El tema (claro/oscuro) sigue la configuración del sistema; el botón
**Tema: …** fuerza día o noche solo durante la sesión.

### El contenido del PDF nunca se toca

El corte se hace **recalculando cajas de página**: se crean diccionarios de
página nuevos —dos por cada página de origen— con el `MediaBox` de cada
mitad. Streams, imágenes, fuentes, perfiles ICC, metadatos XMP, etc. se
copian **verbatim, byte a byte**, incluidos los objetos dentro de ObjStm y
los xref streams. El PDF de entrada no se modifica jamás y la escritura es
atómica (`.part` + rename al destino).

### Solapamiento: el extra de papel

El solapamiento es **un extra de papel para poder encajar las imágenes
centrales en el caso de que en el centro haya impresión**: cada mitad se
extiende unos milímetros más allá de la línea de corte, de modo que ambas
comparten la franja central y la imagen del centro no se pierde.

- Se indica en **mm** (campo de 2 dígitos); un valor inválido se trata como
  `0`.
- Con `0` el corte es exacto por la mitad; cada milímetro de solapamiento
  añade la misma cantidad de papel a cada mitad (`s = mm × 2.835 pt` más
  allá de la línea de corte).

### Validaciones y mensajes

| Caso | Mensaje / comportamiento |
|---|---|
| PDF cifrado | `PDF cifrado: no es compatible con el cortador` |
| PDF sin páginas | `el PDF no tiene páginas` |
| Error al cargar | `Error al cargar el PDF: …` |
| Solapamiento no numérico | se trata como `0` |
| Campo de solapamiento | máximo 2 caracteres |
| PDF corrupto | error legible `Error: …` (nunca un pánico) |

## ¿Para qué se usa? Ejemplo real: partir el pliego para la digital

En artes gráficas los trazados grandes se imprimen en **offset** sobre
pliegos de gran formato (p. ej. 640×450 mm). Para validarlos en **máquinas
digitales** —que no admiten ese tamaño— el pliego se **parte por la mitad**.
El corte se hace recalculando las cajas de página: el PDF de arte queda
intacto.

### 1. El original: las dos caras del pliego

La línea roja punteada (añadida solo para la explicación) marca dónde se
parte cada cara por la mitad.

![Imposición de las caras A y B de un pliego](docs/ejemplo_1_original.jpg)

### 2. Partidas por la mitad con *Cortar PDF 2027*

Cada cara queda partida en dos mitades: el PDF de salida tiene el doble de
páginas, listas para la digital. Obsérvese que los pares contiguos (1-2,
3-4) son las dos mitades de una **misma cara**: así llegaban al PDF, y así
no cuadran en la impresora.

![Las dos caras partidas en cuatro mitades](docs/ejemplo_2_cortado.jpg)

El paso siguiente —reordenar las mitades para que las páginas contiguas de
la impresora vuelvan a corresponder— lo hace
[*Mover Páginas 2027*](https://github.com/japr99/Mover_paginas_PDF_pliegos).

Si el pliego lleva impresión justo en la zona del corte, se activa el
**solapamiento** (sección anterior) para que las imágenes centrales no se
pierdan y las mitades puedan encajar.

## Compilar

### macOS (app universal: Apple Silicon + Intel)

```bash
./build_app.sh
```

Genera `Cortar PDF 2027.app` (firmada ad-hoc) en la carpeta del proyecto.

### Windows 11

```powershell
.\build.ps1        # o a mano: cargo build --release
```

El binario queda en `target\release\cortar_pdf_2027.exe` y `build.ps1` deja
una copia como `Cortar PDF 2027.exe` (autónomo, no necesita instalador).
Guía completa en [`COMPILAR_WINDOWS.md`](COMPILAR_WINDOWS.md).

## Tests

```bash
cargo test --release
```

3 tests de integración, todos **sintéticos** (no necesitan ningún PDF del
disco): corte a lo ancho sobre un PDF con `MediaBox` heredado y página
rotada (cajas exactas de las mitades, `Rotate` conservado, `Resources`
materializado, salida que carga con lopdf), corte a lo alto con solapamiento
de 10 mm (cajas exactas con el extra) y error legible ante un PDF corrupto.

## Estructura

```
src/
├── main.rs          # arranque (eframe)
├── lib.rs           # librería (motor + UI + config)
├── config.rs        # selección de tema día/noche
├── ui.rs            # interfaz egui (hilo de trabajo + mpsc)
└── pdf/
    ├── parse.rs     # parser de PDF streaming (xref, ObjStm, diccionarios)
    └── cut.rs       # motor de corte + escritura verbatim
tests/
└── integration.rs   # 3 tests de integración (sintéticos)
examples/
└── bench_cut.rs     # bench de corte (recibe el PDF por argumento)
docs/
└── *.jpg            # imágenes del ejemplo del README
```

## Detalles técnicos

- Escritura **atómica**: archivo `.part` + rename al destino.
- Cajas calculadas en puntos (1 mm = 2.835 pt); el solapamiento extiende
  cada mitad `s = mm × 2.835` pt más allá de la línea de corte.
- La herencia de `/Pages` se materializa en cada página nueva; `/Rotate`,
  `/Contents` y todos los objetos se conservan; el `/Pages` raíz nuevo
  reutiliza el número del original (el catálogo se copia intacto).
- Dependencias: `eframe`/`egui` 0.29 (glow), `rfd`, `flate2`, `dark-light`.
- Versión: **2.1.0** · pie de la app: `JAPR 2027 - Version 2.1`.

---

**JAPR - 2027** · v2.1 · Licencia: MIT