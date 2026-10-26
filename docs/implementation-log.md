# Implementation log

Registro cronológico de lo implementado. La arquitectura está en
[docs/diseno.md](./diseno.md); lo pendiente, en [docs/backlog.md](./backlog.md);
y las decisiones, en [docs/decisiones/](./decisiones/).

Resumen: app de escritorio (Rust/Tauri + React) que extrae las tablas de
resultados de informes PDF y las consolida por tipo. El motor
(`crates/engine`) es determinista y testeable sin interfaz; los perfiles
(`default`, `pivote`, `bc_wqi`) definen la forma de cada hoja; y los
**proyectos** acumulan informes en el tiempo y regeneran un Excel de solo
lectura. El resto del documento es el detalle cronológico.

## 2026-09-28 — Migración a Rust + Tauri

- `a6cd1c0` app de escritorio Consucaribe para extraer tablas de PDF.
- `acffd7f` motor de extracción reimplementado en Rust (`crates/engine`,
  `pdfsink-rs` + `rust_xlsxwriter`). Se archiva el sidecar Python en
  `archive/python-sidecar/` como referencia.
- `980f020` la app ejecuta el motor directamente con comandos Tauri.
- `000f707` fusión de tablas con el mismo encabezado dentro de un documento.

## 2026-09-28 — Interfaz y revisión

- `8501119` análisis responsive con progreso explícito y confirmación.
- `aa4c2e7` una sola acción de exportación en el paso final.
- `ce7e5b8` opciones en línea en vez de un panel oculto.
- `0c8b211` / `297ef3f` ocultar tablas y columnas, de forma global, respetado
  al exportar.
- `3907b3e` colapso de celdas combinadas, ocultado por índice y scroll
  contenido.
- `c120143` descarte de filas de encabezado repetidas; ocultar cualquier
  columna, incluida la de metadatos.
- `c25496e` checks de columnas siempre visibles; tabla actual más clara.
- `84b49ae` ocultar filas individuales.
- `c8c68fa` anexar hojas cuando el libro destino ya existe.

## 2026-09-28 — Motor: encabezados y secciones

- `9f587a3` tratamiento prudente de encabezados de varias filas y limpieza de
  secciones.
- `a0d7d4a` columna `Sección` para distinguir secciones de una tabla.
- `39c3058` subencabezado bajo el encabezado y filas de conteo por sección.

## 2026-09-28 — Exportación y ajustes

- `8b07133` renombrar y reordenar columnas por tipo de tabla.
- `66d10a1` recordar últimos ajustes y modo de exportación.
- `9b09a06` se elimina la exportación por tabla.
- `96d4f6d` cancelar un análisis en curso.

## 2026-09-28 / 2026-09-29 — CI y empaquetado

- `329d116` workflow de Forgejo para Windows cross-build y Flatpak.
- `efd7884` se corrige la evaluación del cross de Windows y se añade el
  paquete Nix; **se descarta Flatpak**.
- `2e47a83`…`b1482af` ajustes del runner sin `nixbld`: config de Nix,
  PATH del Nix existente, `upload-artifact@v3`.
- `bf922ee` cross mingw estándar de nixpkgs, sin `winpthreads` custom.
- `9f77a67` instalar deps raíz para disponer del CLI de Tauri.
- `643b822` `icon.ico` para el recurso de Windows.
- `d5ef568` `-L` de winpthreads en el enlace.
- `aecbcb5` → `f80fc55` se pasa de un `.exe` suelto a un **instalador NSIS**
  (incluye WebView2Loader.dll y puede arrancar el runtime WebView2).
- `cbba8df` `src-tauri/Cargo.toml` como fuente única de la versión
  (`scripts/sync-version.mjs` la propaga a `tauri.conf.json` y a los
  `package.json`; el flake la lee con `lib.importTOML`).

## 2026-09-29 — Columnas y persistencia

- `c22bf33` cancelar responsive y ocultar/renombrar/reordenar columnas en el
  sitio.
- `2059d8a` drag-to-reorder con `ref` (no estado) y renombrado de columnas sin
  nombre.
- `5cc9138` se omiten columnas sin cabecera ni datos.
- `27a6639` configuración de columnas persistida por firma de encabezado;
  claves únicas para nombres duplicados.
- `e47864b` / `053f4ee` tope de persistencia de configs de columnas (5 MB).

## 2026-09-29 — Revisión: usabilidad

- Botón "Analizar los archivos" movido a un panel lateral pegajoso, para que
  no se pierda al hacer scroll con muchos archivos.
- Doble clic en un archivo, tabla o grupo consolidado abre el PDF de origen
  con la aplicación por defecto (comando Rust `open_file`, sin plugins). En
  NixOS se quita `NIXOS_XDG_OPEN_USE_PORTAL` para no depender del portal (que
  no lanzaba OnlyOffice), con `gio open` como respaldo. El motor solo expone el
  nombre del archivo, así que la app resuelve la ruta completa desde los PDF
  seleccionados. También hay un botón de "Abrir PDF" en cada fila.
- Estados de selección y preview **independientes** para "Por archivo" y
  "Consolidado": cambiar de vista conserva la tabla elegida en cada una.
- Al anexar a un libro existente con `Indice`, se **amplía** el índice con las
  nuevas filas (reeescribiendo los nombres de hoja si hubo colisión) en vez de
  descartar el índice generado.

## 2026-09-29 — Documentación

- Se crean `docs/backlog.md` y `docs/implementation-log.md`. No existía
  documentación de diseño previa.

## 2026-10-02 — Perfiles de consolidación (Fase 1: mecanismo)

Enfoque **híbrido (C)**: perfiles predefinidos en el motor, con dos formas de
definirlos y con ciclo de vida (activo/archivado). La app solo los asigna.

- Nuevo `crates/engine/src/profiles.rs`:
  - `TableConfig`/`TableConfigs` (antes `ColumnConfig`/`ColumnConfigs`) con
    `profile` y `params`; `serde(default)` → compatible con lo ya guardado.
  - `ProfileInfo` + `ProfileStatus` (activo/archivado) y registro `registry()`;
    `list_profiles()` publica activos y archivados.
  - `ProfileImpl::Native(fn)` (Rust, para cálculos) y `ProfileImpl::Steps(Vec<Step>)`
    (DSL declarativa: `Emit`/`Keep`/`Drop`/`Rename`/`Order`) como costura de la
    Fase 2.
  - `ProfileBlock { title, columns, data_start, rows }`: la hoja consolidada es
    una secuencia de bloques apilados en la **misma hoja**.
  - `default` = `excel::default_group_profile` (comportamiento actual intacto).
- La exportación de grupos pasa por `build_profile`; si el `id` no existe, cae
  al perfil por defecto.
- Tauri: comando `profiles()`; el argumento IPC `columns` → `configs`.
- Frontend: tipo `TableConfig`; `getProfiles()`; selector "Perfil" en la franja
  de configuración por firma; persistencia migrada a `consucaribe.tables.v1`
  (lee la clave vieja `consucaribe.columns.v1` y añade `profile:"default"`).
- Tests: `eval_steps`, `list_profiles` y fallback del perfil desconocido. El
  resto de la suite (7 lib + 13 corpus) sigue verde.

Nota (actualizada): con solo el perfil `default` el resultado no cambia. La
vista previa consciente del perfil, el pivote y los índices se implementaron
después (ver las secciones siguientes de este log).

## 2026-10-02 — Fix de arranque: `EGL_BAD_PARAMETER` (desajuste de nixpkgs)

La app dejó de abrir con `Could not create default EGL display:
EGL_BAD_PARAMETER. Aborting...` tras un `nixos-rebuild` del sistema.

- **No era la app**: se comprobó que el commit anterior (el que funcionaba)
  también abortaba tras el update. Tampoco eran los perfiles ni ningún cambio
  reciente.
- **Causa**: el sistema avanzó su `nixpkgs` (`8ce4ef6` → `c59305b`, Mesa 26.2.3
  y WebKitGTK 2.54) mientras el `flake.lock` de la app seguía en `7a0f122`
  (Mesa/`mesa-libgbm` 26.1.3). El WebProcess del devShell usaba `libgbm` viejo
  con el driver EGL del sistema nuevo → `EGL_BAD_PARAMETER`.
- **Fix**: `nix flake update nixpkgs` en este repo para igualar la revisión del
  sistema (`c59305b`). Con WebKitGTK 2.54 la app arranca sin abortar
  (verificado en default, `GDK_BACKEND=wayland` y `GDK_BACKEND=x11`).
- Se mantiene el workaround original que prefiere X11 en Wayland (por el bug de
  DPI), y se endurece `applyScale` en el frontend para tolerar un
  `devicePixelRatio` inválido.
- Regla para el futuro: al actualizar el sistema, actualizar también el pin de
  `nixpkgs` del flake de la app (ver backlog).

## 2026-10-02 — Perfiles Fase 2.1: perfil `pivote` (matriz) y vista previa

Primer perfil real: convierte el grupo consolidado (formato largo) en una
**matriz** (filas = variable, columnas = muestra).

- `ProfileBlock` gana `extra_header_rows: Vec<Vec<String>>` (cabecera
  multinivel); `write_group_blocks` las escribe por encima de `columns`. El
  perfil `default` lo deja vacío (sin cambios).
- Nuevo perfil `pivote` (Native) en `profiles.rs`:
  - `params` (todos opcionales y sobrescribibles): `row_key`, `value`,
    `column_key`, `header_levels`, `row_header_label`, `on_duplicate`
    (`first|last|join|sum|average`), `column_order`.
  - `FieldSource`: `meta` / `column` / `filename_date` / `filename_part` /
    `const`; las columnas y su cabecera salen de **metadatos** o del **nombre
    del archivo**.
  - **Detección automática** sin configurar nada: fila = columna con
    "variable/parámetro/descripción"; valor = "resultado/valor"; columnas por
    `Código Muestra` (o `Archivo`); cabecera = fecha del nombre + metadatos.
- Vista previa consciente del perfil: `get_group` devuelve `blocks` (con
  `header_rows`); el frontend muestra la matriz de solo lectura (`MatrixTable`)
  cuando el perfil no es `default`, y oculta los controles de columna (que no
  aplican al pivote).
- Herramientas de diagnóstico de solo lectura: `examples/inspect.rs` (volcado
  de encabezados/metadatos reales) y `examples/pivot_demo.rs`.
- Validado con los 3 PDF de laboratorio (grupo de 148 filas): la matriz sale con
  `FECHA`/`SITIO`/`ID MUESTRA`/`PARÁMETROS` y las variables (`DQO`, `DBO5`, …)
  como filas — misma forma que `BC_WQI`.

Alcance actual: sólo `BC_WQI` (agua subterránea/laboratorio). Faltan informes de
los demás programas. Base de parámetros/límites: **Decreto 1076 de 2015, págs.
241-242** (lo resaltado) para la Fase 2.2.

## 2026-10-02 — Agrupación por programa (no mezclar programas)

- `consolidate` agrupaba **solo por encabezado**, así que The surface-water point The surface-water point
  (agua superficial) y los pozos (agua subterránea) —cuyos encabezados solo
  difieren en la tilde de `TÉCNICA`/`TECNICA`— se fusionaban en un mismo grupo
  de 148 filas. Incorrecto: son programas distintos.
- `ExtractionSettings.group_rules`: reglas por palabra clave que asignan un
  **programa** a cada muestra, aplicadas a `Referencia Cliente` y al nombre del
  archivo (sin distinguir mayúsculas ni tildes). Por defecto:
  `pozo` → `agua_subterranea`; `the surface-water point` y `the surface-water point` → `agua_superficial`.
- La firma de grupo pasa a ser **encabezado + programa** (`group_signature`), y
  la de cada tabla también (`table_signature`), de modo que la configuración
  (columnas/perfil) es por programa y "Por archivo"/"Consolidado" siguen
  compartiendo clave.
- Verificado con los 3 PDF de laboratorio: **2 grupos** (The surface-water point 36 filas /
  pozos 112 filas); los pozos del mismo programa siguen fusionados.

## 2026-10-02 — Proyectos acumulativos (Fase 1: motor)

Primera fase de la decisión [ADR 0001](./decisiones/0001-proyectos-acumulativos.md).

- `models::Table` ahora deriva `Deserialize` (antes solo `Serialize`), para poder
  persistir la extracción en el cache del proyecto.
- Perfil `pivote`: nuevas claves de `params`
  - `column_sort`: lista de etiquetas de `header_levels` (p. ej. `["SITIO","FECHA"]`)
    con comparación **natural** (`P2` antes que `P11`).
  - `column_order`: orden manual explícito por id de columna, gana sobre el
    automático.
- Tests: orden natural por sitio y override manual.

## 2026-10-02 — Proyectos acumulativos (Fase 2: backend)

- Nuevo `src-tauri/src/project.rs`: almacén en `<app_data>/projects/<id>/` con
  `project.json` (nombre, salida, fechas), `sources/` (copia de los PDF) y
  `cache.json` (tablas + huella de ajustes + hash por fuente).
- Al añadir un lote: copia los PDF, re-extrae **solo lo nuevo o cambiado** y
  deduplica por `Código Muestra` (gana el último). Re-analizar es idempotente.
- Comandos Tauri: `list_projects`, `create_project`, `delete_project`,
  `open_project`, `add_sources`, `remove_source`. El proyecto abierto se carga
  como `Job` (id `project-<id>`), así `get_group`/`get_table`/`set_visibility`
  no cambian.
- `export_all` en un proyecto escribe en su ruta de salida, **regenera** el
  libro (`append_if_exists = false`) y marca el `.xlsx` como **solo lectura**.
- `apply_settings` en un proyecto re-extrae desde las copias (no se guarda
  `raw` en memoria para proyectos).
- Tests: acumulación con dedup por `Código Muestra` y reutilización del cache.

## 2026-10-02 — Proyectos acumulativos (Fase 3: frontend)

- Pantalla de proyectos (`ProjectPicker`): listar, crear (nombre + ruta del
  `.xlsx`) y eliminar.
- El flujo principal ocurre dentro de un proyecto: la cabecera muestra el
  nombre y "Cambiar de proyecto". En el paso 1 se listan los informes
  acumulados (con botón para quitarlos del proyecto) y el botón pasa a
  **"Añadir lote"**.
- `lib/api.ts`: `listProjects`/`createProject`/`deleteProject`/`openProject`/
  `addSources`/`removeSource`; `exportAll` acepta una ruta fija (la del
  proyecto) y omite el diálogo.
- Cancelación re-cableada: `project::rebuild` revisa el flag de cancelación
  entre fuentes.

## 2026-10-02 — UI de orden de columnas (matriz)

- En modo matriz, la franja de configuración permite elegir hasta dos claves de
  orden (`column_sort`, p. ej. `SITIO` y luego `FECHA`) y avisa si hay un orden
  manual activo.
- Arrastrar las cabeceras de columna en la vista previa fija el **orden manual**
  (`column_order`); "Restablecer orden" vuelve al automático.
- Cambiar el orden automático descarta el orden manual previo.

## 2026-10-02 — Revisión: agrupar por programa y exportar con casillas

- **Fix OS error 13 al reexportar**: el `.xlsx` del proyecto queda de solo
  lectura; antes de regenerarlo se le devuelve la escritura y se vuelve a marcar
  al terminar.
- **Revisión**: la lista de consolidados se agrupa por **programa** (p. ej.
  "Agua subterránea", "Agua superficial") con `GroupInfo.program`
  (`engine::program_of_signature`). El botón muestra hasta 3 columnas de la
  cabecera y el encabezado completo en el tooltip.
- **Exportación**: se reemplazan las 3 opciones por **dos casillas** ("Una hoja
  por informe" y "Hojas consolidadas"); se genera un único archivo con lo
  marcado (siempre al menos una).
- Con ambas marcadas aparece **"Generar en archivos separados"**: escribe
  `<salida>_por_informe.xlsx` y `<salida>_consolidado.xlsx` en vez de uno solo.
  El comando `export_all` ahora respeta la ruta que pida el cliente.

## 2026-10-02 — Informe BC WQI más parecido al modelo

- El informe ahora encadena **cinco bloques**: *Todos los parámetros* (sin
  prefiltro, arriba), *Parámetros con restricción*, *Parámetros con
  incumplimiento*, *Resumen de excedencias* y *Cálculo del índice*.
- Las matrices añaden las columnas **Excesos** y **Máximo** por parámetro.
- **Resaltado**: las celdas que superan el límite se pintan (rojo) tanto en el
  Excel (`ProfileBlock.highlights`) como en la vista previa; así se ve **qué
  pozos/muestras** se excedieron.
- El **arrastre** de columnas queda solo en las tablas-matriz y reordena usando
  las columnas de muestra (no las de Excesos/Máximo).
- Se agrega la columna **"Límite"** (el máximo permitido por la ley) en todas
  las matrices, resaltada en **amarillo** (`ProfileBlock.limit_columns`), como
  en el modelo. El resto de columnas de valores que superan el límite siguen en
  rojo.

## 2026-10-02 — Ajustes del informe BC WQI y del Excel

- **Abrir PDF de origen** en proyectos: nuevo comando `open_source`; como el
  archivo es la copia dentro de la carpeta del proyecto, la app resuelve la ruta
  desde las fuentes del trabajo (antes fallaba buscando en los PDF seleccionados).
- El perfil `bc_wqi` también admite **orden de columnas** (claves + arrastrar),
  igual que la tabla comparativa.
- La matriz de parámetros con restricción añade las columnas **Excesos** y
  **Máximo** por parámetro; la tabla de excedidos añade **Excesos**.
- **Excel más legible**: las hojas de bloques llevan margen superior e izquierdo,
  cabeceras en **negrita con fondo claro** y la primera columna (etiquetas) en
  negrita.

## 2026-10-02 — Perfil `bc_wqi` (índice BC WQI)

- Nuevo perfil nativo `bc_wqi` ("Índice BC WQI"): reutiliza el pivote para la
  matriz base y emite tres bloques —matriz de **parámetros con restricción**,
  tabla de **parámetros que excedieron** y **cálculo del índice**.
- Límites incorporados del **Decreto 1076 (págs. 241-242)** (23 parámetros, con
  rango para Boro y pH), sobrescribibles vía `params.limits`.
- Fórmula reconstruida del libro y validada con datos reales:
  `F1 = ONA/OM × 100`, `F2 = m/M × 100`, `F3 = máx(1 − límite/valor_máximo)`,
  `IBCWQI = √(F1² + F2² + (F3/3)²)`, índice `= IBCWQI/1.45` y clasificación
  EXCELENTE / BUENO / ACEPTABLE / EN EL LÍMITE / POBRE.
- En la UI el orden de columnas (claves/arrastrar) queda solo para `pivote`; el
  informe BC WQI no lo necesita.
- Ejemplo de diagnóstico: `examples/bc_wqi_demo.rs`.

## 2026-10-02 — Limpieza y robustez del cache de proyectos

- **Quitar un informe**: borra su copia en `sources/` y reconstruye el cache,
  así que sus tablas desaparecen del proyecto.
- **Borrar el proyecto**: elimina toda la carpeta (copias de PDF + cache +
  metadata). El `.xlsx` de salida no se toca (está donde el usuario lo eligió).
- El mensaje de confirmación ahora dice la verdad: **se borran las copias**.
- El cache guarda una `version`; si el formato cambia (o el cache es viejo) se
  re-extrae solo.
- `load` verifica además que la lista de PDF en disco **coincida** con la del
  cache: si agregás o quitás un archivo fuera de la app, se regenera.
- El `id` del proyecto se valida (sin separadores de ruta ni `..`).

## 2026-10-02 — Usabilidad: tamaño en la primera vista y duplicados

- El selector **Tamaño** también aparece en la pantalla de proyectos, para
  agrandar la interfaz desde el primer paso.
- Al "Añadir lote", los informes que **ya están en el proyecto** (mismo nombre
  de archivo) se marcan con "Ya estaba agregado" y **no se vuelven a analizar**;
  el contador y el botón usan solo los archivos nuevos. Si todos son
  duplicados, se avisa y el botón queda deshabilitado.
- Aclaración: al añadir un lote la app **copia** los PDF dentro del proyecto
  (`<app_data>/projects/<id>/sources/`), no solo guarda la ruta.

## 2026-10-02 — Fix: no colapsar informes sin `Código Muestra`

El dedup de muestras de los proyectos usaba el nombre del archivo como
identidad cuando faltaba `Código Muestra`, así que un informe con varias tablas
(p. ej. `Monitoreo Biogas`) quedaba reducido a una sola. Ahora el dedup es por
archivo/muestra: solo colapsa archivos con el mismo `Código Muestra` (gana el
último) y conserva siempre los que no traen código. El motor no estaba afectado
(el biogás se extrae en 14 tablas → 9 grupos).

## 2026-10-03 — Revisión de bugs, límites, valores a mano y ajustes en la app

Rama `revision-octubre`.

**Proyectos**

- Un PDF ilegible ya no bloquea el proyecto: queda en la lista con su motivo y
  se puede quitar. Antes fallaba cada apertura.
- El cache guarda las tablas de todas las fuentes y deduplica al leer: quitar
  el informe que "ganaba" ya no hace desaparecer la muestra. `CACHE_VERSION` 3
  (los proyectos se re-extraen una vez).
- La lista de informes incluye duplicados, PDF sin tablas e ilegibles.
- La huella del cache ignora los ajustes de vista.
- El export escribe a un temporal y reemplaza el Excel al final.
- Barra de progreso al añadir un lote.
- Lo desmarcado (tablas, consolidados, filas) se guarda en `selection.json` y
  sobrevive a reabrir el proyecto y a añadir o quitar informes.

**Revisión**

- Lo desmarcado se conserva al cambiar un ajuste de vista.
- Las filas ocultas de un grupo se identifican por su posición entre todas las
  entradas: ocultar otra tabla ya no las corre.
- Claves de columna iguales en todas las vistas (`resultado#2` por aparición,
  procedencia con `@`). Se reinició la configuración de columnas guardada.
- Casilla por tipo de tabla para **números con punto decimal**.

**BC WQI**

- Emparejado de límites tolerante, nombres alternativos y sugerencias a una
  letra de distancia que el usuario confirma (ver `diseno.md` §6).
- `**pH` ahora cuenta (antes no se reconocía por los asteriscos). El Molibdeno
  no viene en los informes: lo mide otro laboratorio y se escribe a mano.
- Boro: solo incumple por encima de 4,0, como el libro modelo.
- Incumplimiento por debajo del mínimo: `1 − valor/mínimo` (antes daba
  negativo).
- Valores calculados con coma decimal; límite y máximo sin redondear.
- La vista previa muestra los excedidos en rojo y la columna de límite.

**Valores a mano** (`pivote` y `bc_wqi`)

- Doble clic en una celda de la matriz la corrige; la corrección se aplica a
  las tablas del informe, así que llega a todas las hojas.
- "Llenar toda la fila" para un parámetro sin dato; vale para las muestras
  presentes en ese momento.
- Se guardan en el proyecto (`manual.json`). En el Excel no se distinguen.

**Aplicación**

- Ajustes compartidos en `<app_data>/settings.json` en vez de `localStorage`.
- Se quitó el flujo sin proyecto (comando `extract`, `open_file`, etc.).
- Más separación entre tablas en el Excel.

**Descartado por ahora**: el informe anual (se construyó y se retiró; ver
backlog).

## 2026-10-04 — Perfil `ccme_wqi` y tabla comparativa archivada

- Nuevo perfil **Índice CCME WQI** sobre la misma matriz que el BC WQI: tabla
  de parámetros con restricción (ensayos que exceden, realizados, máximo y
  promedio), tabla de **excursiones** de los que incumplen y cálculo del índice
  con la fórmula estándar. Comparte emparejado de límites, valores a mano y
  avisos con `bc_wqi` (`wqi_compute`).
- Sus límites son los del BC WQI más coliformes fecales (1000), coliformes
  totales (5000), consumo de permanganato (3000) y nitrato (0,2).
- Los recuentos en notación científica (`2,0E1`) ya se leen como número.
- Las excursiones coinciden con las del libro modelo para la muestra 441542;
  el índice final no, porque el libro se aparta de la fórmula (ver `diseno.md`).
- **Tabla comparativa** (`pivote`) pasa a *archivado*.

## 2026-10-05 — Molibdeno de otro laboratorio, «menor que» señalados y tildes

Con 53 informes nuevos en `muestras/Muestras/` (21 de pozos de abril, 15 de
pozos "The reference sample" de marzo y 21 de molibdeno de un segundo laboratorio):

- **El molibdeno entra solo.** El informe del segundo laboratorio titula la
  columna del resultado con la muestra; al extraerlo queda como `Resultado` y
  la muestra pasa a los metadatos. Las matrices (`bc_wqi`, `ccme_wqi`,
  `pivote`) se completan con las mediciones de la misma muestra que haya en
  otros tipos de tabla (`supplement_values`), solo en celdas vacías.
- La deduplicación de proyectos compara muestra **y tipo de tabla**: antes el
  informe de molibdeno habría reemplazado al principal (mismo `Código
  Muestra`). Sube `CACHE_VERSION` para re-extraer.
- **«Menor que» por encima del límite** (`<0,50` con límite 0,2): sigue
  contando como incumplimiento y ahora se señala en naranja (app y Excel), con
  nota al pie y una fila en el cálculo.
- **Tildes en la detección de columnas**: `DESCRIPCIÓN` y `Parámetro` no se
  reconocían como columna de parámetro; los informes The reference sample daban un índice
  vacío ("EXCELENTE" con 0 mediciones).
- Con los 21 informes de abril: BC WQI 34,12 (antes 35,67 sin molibdeno) y
  CCME WQI 45,12 (antes 44,32); 12 de los 135 incumplimientos del CCME son
  nitratos `<0,50`.

## 2026-10-05 — Pozos The reference sample en la misma matriz, como el libro modelo

El libro modelo (`BC_WQI`, `CCME WQI`, `SUBT_2026_1`) calcula un solo índice
con los pozos del relleno y los The reference sample juntos.

- Los dos juegos de nombres de columna del laboratorio se tratan como el mismo
  tipo de tabla (`canonical_header`): un solo grupo, una sola matriz.
- Parámetros de las matrices de los índices en **orden alfabético**.
- Columnas de los pozos The reference sample en **verde claro** (app y Excel) y, por
  defecto, después de las demás.
- Con los 36 informes de pozos de muestra: BC WQI 35,60 y CCME WQI 45,75. El
  molibdeno solo viene para las 21 muestras de abril.

## 2026-10-07 — Varias hojas por tipo de tabla

- Un mismo grupo consolidado puede producir **varias salidas**, cada una en su
  propia hoja, reutilizando las mismas tablas extraídas (por ejemplo, BC WQI y
  CCME WQI). Los bloques de cada índice permanecen apilados en su hoja.
- Las salidas se pueden activar/desactivar por tipo de tabla. La vista previa
  permite cambiar entre las hojas seleccionadas.
- La interfaz presenta nombres y explicaciones legibles, con casillas grandes,
  y mantiene al menos una hoja activa.
- Las configuraciones antiguas de un solo perfil se migran automáticamente a
  una salida. La salida que se desactiva conserva sus parámetros por si se
  vuelve a activar.
- El libro exportado añade una entrada de índice por cada hoja generada; los
  nombres de las hojas conservan el perfil dentro del límite de Excel.
- Ocultar la hoja consolidada de molibdeno ya no quita sus valores de los índices;
  sí se respetan los informes o filas ocultos individualmente.

## 2026-10-08 — «Menor que» no concluyentes fuera del cálculo

- Un resultado reportado como `<X` cuyo **límite de detección supera el límite
  legal** (p. ej. `<0,50` con límite 0,2) ya **no entra en el cálculo del
  índice**: no cuenta ni como ensayo realizado (M) ni como incumplimiento (m),
  ni como máximo, ni en las excursiones. Antes se contaba como incumplimiento.
- Sigue señalado en **naranja** en la app y en el Excel, con la nota al pie.
- El índice añade un bloque **«Resultados no concluyentes (no cuentan en el
  índice)»** con parámetro, límite de detección, límite legal, número de
  mediciones y muestras. Va antes del cálculo (BC WQI y CCME WQI); el título y
  la nota al pie explican el criterio.
- Un `<X` con `X` por debajo del límite legal sí es concluyente: cumple y
  cuenta como un ensayo normal.
- La app deja de mostrar estos límites como «sin dato» cuando lo único que hay
  son resultados no concluyentes.

## 2026-10-08 — Desplazamiento de las tablas con las flechas

- En la revisión (paso 2), las flechas desplazan la tabla de la vista previa
  con movimiento suave: ↑/↓ en vertical, ←/→ en horizontal.
- Se mueve el contenedor que está bajo el cursor (así funciona también con las
  matrices, donde cada bloque tiene su propio scroll horizontal); si no hay
  cursor, el de la tabla activa.
- No se activa mientras se escribe en un campo (renombrar, corregir una celda,
  elegir el orden).

## 2026-10-08 — Perfiles ICOMO e ICOSUS (aguas superficiales)

- Dos perfiles nuevos, **Índice ICOMO** e **Índice ICOSUS**, de los índices de
  contaminación acuática de Ramírez & Viña (1998). Son de **un valor por
  muestra** (no por período como BC/CCME WQI): reutilizan la matriz del pivote y
  añaden los subíndices y la clasificación como filas.
- ICOMO usa DBO5, coliformes totales y oxígeno disuelto; ICOSUS usa sólidos
  suspendidos totales. Las fórmulas se tomaron de las celdas del libro modelo
  (hoja `9.1.A_MaLUNA_3`), no del Anexo 4, que trae algunas mal transcritas.
- Validados contra The surface-water point The surface-water point, muestra 436634: ICOMO 0,7697 (MALA) e
  ICOSUS 0,265 (BUENA).
- Los índices y subíndices se **recortan a 0–1** (la escala del índice); cuando
  el valor crudo se sale del rango, la celda lo indica con «(recortado)». Así
  no aparecen «contaminaciones» negativas ni mayores que 1.
- Queda pendiente el **ICA del IDEAM** (Arroyo The stream / escorrentía), que no
  tiene ejemplo de cálculo en el libro modelo.

## 2026-10-08 — Perfil ICA (IDEAM, aguas superficiales)

- Tercer perfil de un valor por muestra: **Índice ICA (IDEAM)**, para las aguas
  de escorrentía. Cinco variables con peso 0,20: oxígeno disuelto, sólidos
  suspendidos totales, DQO, conductividad eléctrica y pH.
- Las fórmulas se tomaron de la **hoja metodológica oficial del IDEAM** (ICA
  v1.4), no del Anexo 4, que traía mal la rama de pH 8–11 y usaba −3,24 en vez
  de −3,26 en la conductividad.
- El **Cp** (oxígeno de saturación) no lo define el IDEAM; se usa la constante
  **8 mg/L**, como el ICOMO, a la espera de una mejor fuente.
- Los subíndices y el índice se recortan a 0–1 con la marca «(recortado)».
- Sin ejemplo en el libro modelo para validar; se prueba con los datos de campo
  de Arroyo The stream (443723): ICA 0,5941 (REGULAR).
- **Información de campo**: en los informes de escorrentía, el oxígeno disuelto,
  la conductividad y el pH vienen en la línea de texto "información de campo",
  no como filas de la tabla. El extractor (`field_measurements`) los lee de esa
  línea y los añade como filas al primer cuadro de resultados si no están ya
  como variable. Con eso el ICA calcula en los tres puntos de The stream (0,4059 ·
  0,4201 · 0,4174, MALO).
- **Regla de programa**: `the stream → agua_escorrentia`, para que el Arroyo
  The stream quede en su propio grupo (distinto de pozos y de The surface-water point). La interfaz
  deja de guardar/enviar `group_rules`, así las reglas incorporadas aplican sin
  quedar congeladas en ajustes viejos.

## 2026-10-08 — Corrección de errores (revisión del motor y la app)

- **Desigualdades frente al límite**: un resultado con «>» no se evaluaba bien.
  `>0,2` con un máximo de 0,2 no contaba como incumplimiento (se leía como si
  fuera igual a 0,2), y `<4,5`/`>9` con el rango del pH no se marcaban como no
  concluyentes. Ahora `read_measurement` resuelve cada caso: `>X` contra un
  máximo o `<X` contra un mínimo incumplen si el valor alcanza la cota, y son
  «no concluyentes» (cuenta aparte, fuera del índice) cuando no permiten saberlo.
  El sentido contrario se resuelve como cumplimiento (`<0,10` con máximo 0,2).
- **Información de campo**: el valor no debe arrastrar la coma que separa los
  campos (`pH 8,16,`), que impedía leerlo como número. Y el nombre corto `pH`
  ya no se confunde con una variable que empiece igual.
- **Columna del resultado con nombre de muestra**: si el informe no titula la
  columna «Resultado» (la llama como la muestra), las mediciones de campo se
  añaden igual: se usa la última columna, como hace el pivote.
- **`CACHE_VERSION` a 5**: las tablas guardadas ya incluyen las mediciones de
  campo, así que los proyectos existentes se regeneran una vez.
- **Tests de corpus y proyecto** reorientados a la nueva estructura de
  `muestras/` (subcarpetas por tipo de agua); vuelven a correr (15 + 11).

## 2026-10-10 — Matrices: renombres de fila y hoja compuesta

Para acercar la salida al libro modelo (p. ej. la hoja de The surface-water point
`9.1.A_MaLUNA_3`), que apila la matriz y sus índices en una sola hoja y usa
nombres de parámetro curados:

- **`params.row_renames`** (perfil de matriz): renombra las **filas** (los
  parámetros), `{"ALUMINIO TOTAL": "Aluminio"}`. La clave se compara sin tildes
  ni mayúsculas. Se aplica **al final** de construir los bloques, para que los
  perfiles de índice (ICOMO/ICOSUS/ICA) sigan emparejando sus variables por el
  nombre original. Distinto de `TableConfig.renames`, que renombra columnas del
  informe.
- **Orden alfabético** de las filas (por la etiqueta renombrada), como el libro
  modelo. Nació como el parámetro `sort_rows`; se retiró y ahora es siempre
  (ver más abajo).
- **`TableConfig.compose`**: apila **todas** las salidas habilitadas de un tipo
  de tabla en **una sola hoja** (matriz + ICOMO + ICOSUS…), separadas por filas
  en blanco, en vez de una hoja por salida. La vista previa muestra lo mismo.
- En la interfaz: casilla **«Una sola hoja (matriz + índices)»** y **doble clic
  en el nombre de un parámetro** para renombrarlo; los renombres se guardan en
  todas las salidas del grupo, para que la hoja compuesta quede coherente.
- Verificado con The surface-water point 436634: una sola hoja con la matriz ordenada y
  renombrada (Alcalinidad Total, Aluminio…), más los bloques ICOMO (0,7697 MALA)
  e ICOSUS (0,265 BUENA). Tests nuevos: `pivot_renames_rows_and_sorts_them`
  y `compose_stacks_outputs_in_one_sheet` (corpus, 17 en total).
- **Perfil `pivote` reactivado** (estaba archivado): como no se podía marcar en
  «Hojas incluidas», la matriz completa de parámetros nunca se generaba para las
  aguas superficiales. Ahora aparece como «Tabla comparativa» y se puede marcar
  junto a los índices para armar la hoja del libro modelo.
- **Índices autocontenidos + deduplicación**: los perfiles `icomo`/`icosus`/`ica`
  ahora traen delante la **matriz completa**, como `bc_wqi`/`ccme_wqi`, para que
  marcar un índice baste (antes había que juntar a mano el pivote). El bloque de
  la matriz lleva `dedup_key = "matriz"`; al componer varias salidas en una hoja
  se escribe **una sola vez**, así que marcar ICOMO + ICOSUS da matriz + ICOMO +
  ICOSUS sin repetirla (verificado: `TURBIDEZ` aparece 1 vez). Esto evita crear
  un perfil por cada combinación posible a medida que crezcan los índices.
  Test nuevo: `index_profile_includes_the_matrix`.

## 2026-10-10 — Selector de normas (criterios de calidad por uso)

- Nuevo registro de **normas** en el motor (`list_norms`): **agrícola/riego**
  (Decreto 1076, art. 2.2.3.3.9.5, pág. 241) y **pecuario** (art. 2.2.3.3.9.6,
  pág. 242). La agrícola es la que estaba en el código (`default_limits`) y la
  que usa el libro modelo; la pecuaria se añade con sus valores.
- `BcWqiParams.norm` elige la norma; `effective_limits` la usa como base y el
  CCME WQI añade sus cuatro parámetros encima.
- Los ajustes a mano pasan a ser **por norma** (`limits: {norma: [...]}`): un
  cambio solo afecta a esa norma en esa tabla; cambiar de norma no los mezcla.
  Se acepta la forma vieja (lista suelta) como ajustes de la agrícola.
- Interfaz: un panel **Norma** en las salidas de índice, con el selector y una
  tabla editable (mín/máx por parámetro); vaciar las dos cotas devuelve el valor
  del decreto. Todo se recalcula al cambiar la norma o un valor.
- Tests: `norms_change_the_limits_used`, `norm_overrides_only_apply_to_their_norm`,
  `legacy_flat_limits_apply_to_the_agricola_norm` (45 en el motor).

## 2026-10-10 — Límites compartidos y columna «Límite» en el pivote

- La configuración de norma y límites (`norm`, `limits`, `aliases`, `rejected`)
  se extrae a **`LimitParams`**, compartida por el pivote y los índices WQI. La
  maquinaria (`active_norm`, `effective_limits`, `match_limit`) pasa a tomar
  `LimitParams`, y el emparejamiento/conteo se factoriza en `limit_statuses` y
  `apply_limit_column`.
- Se renombran `BcWqiParams`/`BcWqiSummary` a **`WqiParams`/`WqiSummary`** (los
  usan igual BC y CCME) y la vista previa expone **`limits`** (genérico) y
  **`wqi`** en vez de `bc_wqi`.
- El perfil **pivote** puede mostrar la columna **«Límite»** del Decreto 1076
  (`params.show_limits`) con el resaltado de los valores que no cumplen, y su
  propio selector de norma (misma lista que los índices).
- Corrección: al clonar la matriz base, las tablas derivadas de BC/CCME
  (restricción, incumplimiento, excursiones) heredaban `dedup_key = "matriz"`;
  al componer BC + CCME la deduplicación descartaba las intermedias del segundo.
  Solo el bloque matriz lleva la marca.
- Interfaz: el paso **Revisar** pasa a un **panel deslizante** de opciones
  (Hojas / Vista / Formato) con los ajustes globales plegables.
- Tests: `pivot_can_show_the_legal_limit_column`,
  `limit_summary_is_shared_by_pivot_and_wqi`,
  `composed_wqi_keeps_the_intermediate_tables`, `limits_are_listed_alphabetically`
  (47 en el motor + 21 en el corpus).

## 2026-10-10 — Variables alfabéticas en las matrices

- El perfil **`pivote`** (y por tanto todos los índices, que reutilizan su
  matriz) ordena las variables alfabéticamente, como el libro modelo. Se retira
  el parámetro `sort_rows`: ahora es siempre (por la etiqueta renombrada si la
  hay).
- El bloque del índice (subíndices y clasificación) se conserva en su **orden
  lógico**, como el libro modelo.
- Tests: `index_profiles_sort_the_variables_alphabetically`,
  `pivot_renames_rows_and_sorts_them` (22 en el corpus).

## 2026-10-10 — El valor del índice en dorado (como el libro modelo)

- Nuevo campo `ProfileBlock.accent_rows`: filas que se pintan con un color de
  acento. Los perfiles `icomo`, `icosus` e `ica` marcan la fila del **valor del
  índice** (`Indice ICOMO`/`Indice ICOSUS`/`Indice ICA`); en el Excel sale en
  dorado `FFFF66`, como el modelo, y en la vista previa en amarillo.
- Tests: `index_profiles_accent_the_index_row` (23 en el corpus).

## 2026-10-10 — Limpieza: se retira la DSL de perfiles

- Se elimina el DSL declarativo que nunca se usó (`Step`, `eval_steps`,
  `ProfileImpl::Steps`, la tabla `Working`): todos los perfiles del registro son
  funciones nativas. `ProfileDef.imp` pasa a ser directamente un `NativeFn`.
- Sin cambio de comportamiento; un test menos (46 en el motor).

## 2026-10-10 — Trocear `profiles.rs` en módulos

- El archivo de 4.100 líneas pasa a `profiles/` con cinco módulos por
  responsabilidad: `mod` (tipos compartidos, registro, `build_profile`),
  `pivot`, `limits`, `wqi` e `indices`. Sin cambio de comportamiento: la API
  pública se mantiene con reexportaciones.
- Tests: 46 (motor) + 23 (corpus) + 11 (proyecto).

## 2026-10-10 — Trocear `App.tsx`

- Los helpers puros (`asObject`, `programLabel`, `enabledOutputs`,
  `preferredOutputId`, `modeFromFlags`, `withSuffix`) pasan a
  `frontend/src/lib/appUtils.ts`.
- El panel deslizante de opciones de Revisar pasa a
  `components/ReviewOptions.tsx`; `OutputChoices` y `ViewButton`, a sus propios
  archivos. `App.tsx` baja de 2.307 a 1.953 líneas.
- Sin cambio de comportamiento. Pendiente (pase aparte): extraer los **hooks**
  de `App.tsx` (`useReview`, `useProject`, `useExtraction`), que es donde está
  el grueso del estado.

## 2026-10-10 — Notas de release clasificadas

- `scripts/release-notes` genera el cuerpo de una release a partir de los
  commits de un rango, en notación conventional-commits: un **resumen** de
  conteos por tipo y la **lista clasificada** (Novedades, Correcciones,
  Refactorización, Documentación, Tareas…).
- `scripts/publish-release` usa esas notas para el `body` de la release, con el
  rango desde el commit de la release anterior (consultado por la API).
- El workflow de build pasa a `fetch-depth: 0` para poder recorrer la historia.

## 2026-10-10 — Correcciones: composición persistente, índices editables y más

- **`compose` se persiste.** Al normalizar la configuración guardada se omitía
  el campo `compose`, así que la opción «Una sola hoja (matriz + índices)» volvía
  a apagarse al reabrir la app. Ahora se conserva.
- **Los índices ICOMO/ICOSUS/ICA admiten valores a mano.** La interfaz ya dejaba
  editar sus celdas, pero `is_matrix_profile` (que decide a qué perfiles se les
  inyectan y leen los valores escritos a mano) solo incluía pivote, BC y CCME.
  Ahora incluye los tres índices, que reutilizan la misma matriz del pivote.
  Tests: `manual_reaches_the_index_profiles_too` (proyecto),
  `index_profiles_take_manual_values` (motor).
- **`merge_by_signature` respeta el programa.** Al recomponer una tabla partida
  en páginas se comparaba solo el encabezado, así que dos tablas con el mismo
  encabezado pero de programas distintos (otra `Referencia Cliente`) se fundían.
  Ahora usa `group_signature` (encabezado + programa), igual que `consolidate`.
- **El editor de norma ya no pierde la coma.** Los campos de mín/máx aplicaban
  cada tecla contra el backend, que reescribía el valor a medio escribir. Ahora
  guardan lo tecleado en un estado local y lo aplican al salir del campo (o con
  Enter).
- Tests: 47 (motor) + 23 (corpus) + 12 (proyecto).

## 2026-10-11 — Lixiviado: programa, normas de vertimiento/reúso y pivote con dos límites

El cliente aportó un informe de lixiviado tratado (salida de la planta de
osmosis, `2026-04-16 Salida Planta de Osmosis 441907.pdf`) y su tabla de
restricciones (`RESTRICCIONES LIXIVIADOS.xlsx`). Se revisó la normativa:

- **Res. 631 de 2015, art. 14** («Tratamiento y disposición de residuos») es la
  que aplica al vertimiento de lixiviado de un relleno sanitario. El archivo del
  cliente la usaba bien, salvo el cianuro (traía 0,5; la norma pide 1,00).
- **Res. 631 de 2015, art. 15** (categoría «Otros») es la tabla que el archivo
  traía mal rotulada como «reúso en riego».
- El **reúso agrícola** lo define la **Res. 1256 de 2021, art. 5**: la norma
  agrícola del Decreto 1076 art. 2.2.3.3.9.5 **más** doce criterios adicionales
  (conductividad, sodio, cloruros, sulfatos, fluoruros, mercurio, HTP, cianuro
  libre, antimonio, fenoles, nitratos y cloro residual).

Cambios:

- **Programa `agua_lixiviado`**: la regla `osmosis` lo asigna a la salida de la
  planta de osmosis. Etiqueta «Lixiviado (osmosis inversa)» en la interfaz.
- **Tres normas nuevas** en `list_norms`/`norm_limits`: `vertimiento_art14`,
  `vertimiento_art15` y `reuso_riego` (esta última = `default_limits` + los
  criterios de la Res. 1256, con el mercurio al más estricto). Nombres y fuentes
  legales visibles en el selector.
- **Pivote con varias columnas «Límite»**: `PivotParams.limit_norms` (lista de
  normas); cada una añade una columna tras la etiqueta. El resaltado se marca si
  la celda incumple **cualquiera** de las normas. La interfaz de «Vista» cambia
  el interruptor único por una lista de casillas (una columna por norma). Se
  conserva `show_limits` para las configuraciones viejas.
- Muestras movidas a `muestras/muestras-lixiviado/` y la tabla de restricciones a
  `muestras/attachments/`.
- **Panel de opciones**: secciones plegables con la cabecera siempre visible y un
  resumen del estado (`PanelSection`). Las normas van en su propia sección: la
  lista activa las columnas «Límite» del pivote (o la norma del índice) y el
  editor ajusta **solo esas**, sin un selector aparte (`limit_summary` devuelve
  los límites de todas las activas, etiquetados con su norma). Así el panel no da
  saltos al cambiar de perfil o de datos, y aguanta el crecimiento.
- **Lista de la izquierda** (Por archivo / Consolidado): los archivos se pliegan
  (por defecto cerrados; se abre el seleccionado y los que coinciden con la
  búsqueda), con encabezado fijo, buscador por archivo/tabla/grupo, botones
  «Expandir / Contraer todo» y filas más compactas. La virtualización queda
  anotada en el backlog (pierde el Ctrl+F).
- **Programa `agua_colector`**: los colectores del relleno (`Referencia Cliente`
  «Colector …») tienen el mismo formato que The stream pero se catalogan aparte;
  la regla `colector` los separa de `agua_escorrentia`. Etiqueta «Colector».
  Muestras en `muestras/muestras-colectores/`.

Tests: 50 (motor) + 25 (corpus) + 12 (proyecto). El corpus incluye
`osmosis_sample_is_classified_as_lixiviado` (programa + las dos columnas) y
`colectores_and_the stream_are_separate_programs`.

Pendiente de confirmar con el cliente: la columna «reúso» del archivo es en
realidad la tabla del art. 15, y su columna «vertimiento» omite bario, aluminio,
estaño, plata y selenio del art. 14 (se añadieron en la norma).

## 2026-10-18 — Biogás: programa, matriz por chimenea y cálculo de emisiones GEI

El cliente aportó los informes de monitoreo de biogás de ALS
(`Monitoreo Biogas Junio 2026.pdf`, 64 chimeneas; `BIOGÁS_THE REFERENCE SAMPLE_TRIM II.pdf`,
9 chimeneas de las celdas de seguridad) y su hoja de cálculo
(`EJEMPLO CACULO GEI.xlsx`: TABLA 4.4 de mediciones + TABLA 2.5 de emisiones).
Los informes de biogás tienen la tabla **al revés** que los de agua: los puntos
de monitoreo en las filas y los parámetros en las columnas, en mg/m³ y en %.

Cálculo de emisiones (instrucciones del cliente, replicadas de su hoja):

```text
CARGA CO2 (Kg/h)    = CO2 (mg/m3) × Caudal (m3/h) / 1e6
CO2 (Kg/d)          = CARGA CO2 × 24
CO2 (Ton/año)       = CO2 (Kg/d) × 365 / 1000
(lo mismo para CH4)
GEI (Ton CO2eq/año) = CO2 (Ton/año) + 28 × CH4 (Ton/año)
```

El **28** es el potencial de calentamiento global del metano respecto al CO2.

Cambios:

- **Programa `biogas`**: la regla `biogas` lo asigna a los informes de biogás
  (el nombre del archivo basta; con tilde y mayúsculas también). Etiqueta
  «Biogás» en la interfaz.
- **Perfil `biogas`** (`profiles/biogas.rs`): escribe en **una sola hoja** la
  matriz de mediciones (una fila por chimenea) y, cuando el informe trae las
  concentraciones en masa, el bloque de emisiones GEI con una fila por punto de
  monitoreo más una fila **TOTAL** (resaltada). La tabla en porcentajes no trae
  masa, así que en esa hoja solo se escribe la matriz.
- **Emparejado tolerante del encabezado**: el PDF separa el subíndice
  (`CH mg/m3 4`, `H S % 2`); `parameter_key` reúne símbolo y subíndice
  (`ch4`, `h2s`) ignorando la unidad, para hallar CH4, CO2 y caudal.
- El cálculo se hace **solo** si el encabezado está en masa (`mg/m³`); la tabla
  en % se deja como matriz. Las filas sin punto de monitoreo (la fila de
  unidades de un informe) no entran.

Tests: 53 (motor) + 26 (corpus) + 12 (proyecto). El corpus incluye
`biogas_profile_writes_the_matrix_and_the_gei_calculation` (perfil sobre el
informe real: 64 chimeneas + TOTAL, y la hoja compuesta) y
`biogas_reports_are_their_own_program`.

Notas: el informe de 9 chimeneas (The reference sample) trae su tabla en mg/m³ clasificada
como no-resultado por la extracción (encabezado con celdas combinadas), así que
por ahora el cálculo solo se ve en el informe grande. La tabla en % queda en su
propia hoja (mismo encabezado distinto); si se quiere todo junto habría que
unir los dos grupos.

## 2026-10-18 — Extracción: fila de unidades y reconocimiento de biogás

La Tabla 5 (mg/m³) del informe de biogás de 9 chimeneas (The reference sample) salía como
tabla **no-resultado** y con columnas desalineadas: tiene un encabezado de tres
líneas con celdas combinadas, y la fila de unidades (`mg/m3`, `(m/s)`, `%`)
quedaba como fila de datos, lo que impedía colapsar las columnas combinadas (el
dato caía en una columna y la cabecera en la de al lado).

- `is_result_table` reconoce `mg/m` además de `mg/m3`: el PDF parte la unidad
  (`O mg/m 2 3`), así que la tabla ya no se confunde con una no-resultado.
- `is_units_row`: descarta la fila de unidades que sigue a un encabezado de
  varias líneas. Con eso `collapse_merged_columns` colapsa y el encabezado queda
  alineado con los datos (sin columnas fantasma).

Tests: 54 (motor) + 27 (corpus) + 12 (proyecto). El corpus incluye
`the reference sample_biogas_mass_table_is_a_result_and_aligns` y el motor,
`units_row_is_not_data`.

## 2026-10-18 — Biogás: auditoría de las muestras y unidades por forma

Revisión de los dos informes reales de biogás antes de dar el perfil por
cerrado.

- **Datos completos**: las 64 y las 9 chimeneas traen CH4, CO2 y caudal sin
  huecos ni cotas (`<`/`>`), así que el cálculo GEI no se topa con celdas
  vacías. Decisión: una celda que falte sigue contando como 0 (no se marca ni se
  descarta); no se ha visto el caso.
- **Filas de unidades**: la de 9 chimeneas trae una fila de unidades aparte
  (`mg/m3`, `(m/s)`, `%`) que `is_units_row` descarta bien; la de 64 las trae
  dentro del propio encabezado (`CH mg/m3 4`). Ninguna cae como dato ni se pierde
  una fila real: no hay encabezados atípicos sin cubrir en las muestras.
- **Unidades por forma, no por lista** (`profiles/biogas.rs`): `parameter_key` y
  `is_mass_table` reconocían sólo una lista cerrada de unidades. Ahora reconocen
  la forma (`mg/Nm3`, `mg/m³` —con el superíndice—, `mg/m 3`, `mg/l`, `m3/h`,
  `m/s`, `%`), así que un informe en metro cúbico normal ya no deja el cálculo
  GEI en blanco en silencio.

Test: `biogas_mass_units_in_normal_cubic_metres_still_measure` (motor). Total:
55 (motor) + 27 (corpus) + 12 (proyecto).

Nota sobre la hoja del cliente: `EJEMPLO CACULO GEI.xlsx` trae **dos** bloques de
cálculo. El de fórmulas (`L:S`) usa el factor **28** y el caudal medido de su
TABLA 4.4; el de valores fijos (`AA:AH`, la TABLA 2.5 publicada) usa **25** (AR4)
y datos de otra campaña. El correcto es el de **28**, que es el que implementa el
perfil.

## 2026-10-18 — Activación automática de perfiles por programa

Antes, cada tipo de tabla arrancaba con la hoja por defecto y había que marcar a
mano los índices en «Hojas incluidas» (p. ej. «Biogás»). Ahora el motor declara,
por perfil, los programas en los que se activa solo (`ProfileInfo.programs`), y
la interfaz marca esos perfiles al ver un grupo nuevo.

Mapa (derivado del libro modelo `CONSOLIDADO THE LANDFILL 2026.xlsx`, una hoja por
sección del informe):

| Programa | Perfiles que se activan solos |
|---|---|
| `agua_subterranea` | `bc_wqi`, `ccme_wqi` |
| `agua_superficial` | `icomo`, `icosus` |
| `agua_escorrentia` | `icomo`, `icosus`, `ica` |
| `agua_lixiviado` | `pivote` |
| `agua_colector` | `pivote` |
| `biogas` | `biogas` |

Los índices son autocontenidos (traen la matriz), así que no se marca el `pivote`
aparte. Si el programa no tiene perfiles propios, el grupo queda con `default`.
Supuestos pendientes de confirmar: los pozos no llevan ICOMO/ICOSUS y el colector
solo la matriz (no índices).

Cambios: `ProfileInfo` gana `programs` (con `#[serde(default)]`), `info()` lo
recibe; en el frontend, `profilesForProgram` (`appUtils.ts`) y un `useEffect` en
`App.tsx` siembran la configuración del grupo cuando aparece y no tenía ninguna
guardada.

## 2026-10-25 — Nombres de los programas de agua

- `agua_colector` se muestra como **«Agua de escorrentía»** (antes «Colector»).
- `agua_escorrentia` se muestra como **«Arroyo The stream»** (antes «Agua de
  escorrentía»).

Los identificadores internos **no cambian**: van en la firma del grupo (encabezado
+ programa), así que renombrarlos invalidaría las configuraciones y el estado de
visibilidad ya guardados. Solo cambia la etiqueta de `PROGRAM_LABELS`
(`frontend/src/lib/appUtils.ts`).



