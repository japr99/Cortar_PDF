# Compilar "Cortar PDF 2027" en Windows 11

Esta carpeta es multiplataforma: el mismo código compila en macOS (con
`build_app.sh`) y en Windows (con este procedimiento). El `.exe` resultante
es autónomo: no necesita instalador ni carpeta de instalación.

## 1. Instalar Rust (una sola vez)

- Opción A: <https://rustup.rs> → descarga `rustup-init.exe` y ejecútalo.
- Opción B: `winget install Rustlang.Rustup`

Cierra y reabre la terminal después de instalar.

## 2. Copiar el proyecto

Copia esta carpeta al PC (p. ej. `C:\proyectos\cortar_pdf_rust`).
Debe incluir: `src/`, `tests/`, `build.rs`, `Cargo.toml`, `Cargo.lock`,
`icono.ico` (se incrusta en el exe, no hace falta copiar el `.icns`) y
`build.ps1`.

## 3. Compilar

Abre PowerShell en la carpeta y ejecuta:

    cargo build --release

o directamente:

    .\build.ps1

El binario queda en `target\release\cortar_pdf_2027.exe`
(`build.ps1` deja además una copia renombrada a `Cortar PDF 2027.exe`).

## 4. Ejecutar

Doble clic en el exe.

- Si Windows muestra SmartScreen ("Protege tu PC"): **Más información →
  Ejecutar igualmente**. El exe no está firmado; es normal en apps
  personales.
- El resultado se guarda en el Escritorio (`%USERPROFILE%\Desktop`) con el
  nombre `<original> cortado.pdf`.
- La apariencia (claro/oscuro) sigue la configuración del sistema Windows;
  el botón "Tema" fuerza día/noche solo durante la sesión.

## Comprobaciones rápidas en el PC

1. `cargo test` → los tests sintéticos deben pasar.
2. Abrir un PDF, cortar a lo ancho y a lo alto con solapamiento 0 y 2.
3. Verificar el icono en la barra de tareas y el modo oscuro del sistema.

## Actualizar Rust / limpiar

    rustup update
    cargo clean