# Consucaribe

App de escritorio que extrae las tablas de resultados de informes PDF
(informes de ensayos del laboratorio, monitoreo de biogás) y las consolida en
Excel. Las tablas que comparten los mismos encabezados se combinan.

Un único binario Rust + shell de escritorio Tauri v2 (sin sidecar de Python).

## Integración continua (Forgejo)

`.forgejo/workflows/build.yml` tiene un job **windows**: cross-compila
`x86_64-pc-windows-gnu` con el devShell `.#windows` (mingw + fenix), empaqueta
un **instalador NSIS** y lo publica como **release**
(`v<versión>-<número de corrida>`, en la página de Releases del repositorio);
se conservan las 10 más nuevas.

```bash
nix develop .#windows --command bash scripts/build-windows.sh
```

El flake también expone un paquete Linux (`packages.consucaribe`) para instalar
de forma declarativa en NixOS:

```bash
nix build .#default
```

Nota: el CI puede requerir ajustes en el runner (versión de Nix, acciones
disponibles).

## Estructura

```
crates/engine/          motor en Rust (pdfsink-rs + rust_xlsxwriter)
src-tauri/              shell de escritorio; comandos que exponen el motor
frontend/               interfaz React + TypeScript + Tailwind
archive/python-sidecar/ implementación original en Python (referencia/oráculo)
muestras/               PDF y Excel de referencia
```

## App de escritorio (desarrollo)

```bash
npm install                      # CLI de Tauri (raíz)
npm --prefix frontend install    # dependencias del frontend
nix develop -c npm run dev       # compila y abre la ventana
```

La interfaz tiene un selector **Tamaño** (Normal / Grande / Muy grande / Máximo)
que ajusta el tamaño de toda la UI y se recuerda entre sesiones.

### Nota para Linux / Wayland

WebKitGTK (GTK3) puede recibir un DPI inválido en Wayland
(`gdk_screen_get_resolution()` devuelve -1), lo que produce
`devicePixelRatio = -1/96` y colapsa la interfaz. El shell lo detecta y usa
XWayland automáticamente cuando está disponible. Para forzar Wayland:

```bash
GDK_BACKEND=wayland nix develop -c npm run dev
```

## Motor (Rust)

```bash
cargo test -p consucaribe-engine
```

El motor replica el comportamiento del proyecto Python archivado y se valida
contra `muestras/Muestras/` (28 tablas por informe de laboratorio, grupo consolidado de
148 filas, 14 tablas de biogás, filtrado de tablas de resultados, etc.).

## Organización del libro exportado

- `Indice`: lista de hojas del libro.
- `por_archivo`: una hoja por PDF, con todas sus tablas apiladas y rotuladas.
- `por_tipo`: una hoja por tipo de tabla (mismo encabezado), combinando archivos.
- `ambos` (por defecto): las dos anteriores.
- Por defecto solo se incluyen tablas de resultados; se puede desactivar.

## Python archivado

`archive/python-sidecar/` conserva la implementación original (motor + API
FastAPI + CLI). Se puede ejecutar como referencia:

```bash
uv run --project archive/python-sidecar pytest
uv run --project archive/python-sidecar consucaribe -o salida.xlsx muestras/Muestras
```

## Dónde guarda las cosas

- `<datos de la app>/settings.json`: ajustes compartidos por todos los
  proyectos (opciones, tamaño, configuración por tipo de tabla).
- `<datos de la app>/projects/<id>/`: cada proyecto, con la copia de sus PDF, el
  cache de tablas, los valores escritos a mano y lo que se desmarcó.

El Excel se regenera completo en cada exportación y queda de solo lectura.

## Limitaciones actuales

- Los encabezados de varias filas (celdas combinadas) se conservan sólo en su
  fila superior; las filas de subencabezado pueden quedar como filas de datos.
- Perfiles de consolidación disponibles: lista de mediciones, tabla
  comparativa e índice BC WQI. Faltan los de los demás tipos de informe del
  libro de referencia (`muestras/attachments/CONSOLIDADO THE LANDFILL 2026.xlsx`) y
  el informe anual; ver `docs/backlog.md`.
