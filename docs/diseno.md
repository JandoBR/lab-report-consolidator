# Diseño — Consucaribe

Documento de diseño/arquitectura. El detalle cronológico de lo implementado
está en [implementation-log.md](./implementation-log.md); lo pendiente, en
[backlog.md](./backlog.md); y las decisiones de arquitectura, en
[decisiones/](./decisiones/).

## 1. Visión

Aplicación de escritorio que **extrae las tablas de resultados** de informes PDF
(laboratorio y monitoreo ambiental) y las **consolida por tipo de tabla** para
exportarlas a Excel. El usuario final es una persona no técnica de una empresa
pequeña; la app debe ser directa y recordar la configuración.

Objetivo principal de la plataforma: **Windows** (instalador NSIS). Linux se usa
para desarrollo (flake Nix).

## 2. Principios de diseño

- **Determinista**: nada de modelos/IA. La misma entrada produce la misma salida.
- **General**: las reglas no se ajustan a los PDF de muestra; deben servir para
  informes futuros y tipos nuevos.
- **Sin pérdida**: lo que no se usa se **oculta**, no se borra.
- **Perfiles predefinidos**: el motor trae los perfiles; el usuario solo los
  asigna por tipo de tabla.
- **Acumulativo**: los informes llegan en el tiempo; un *proyecto* los acumula.

## 3. Arquitectura

Tres capas, en un workspace de Cargo + frontend:

| Componente | Tecnología | Rol |
|---|---|---|
| `crates/engine` | Rust (librería) | Extracción, consolidación, perfiles, Excel. Sin Tauri. |
| `src-tauri` | Rust + Tauri v2 | Comandos, estado, proyectos, sistema de archivos. |
| `frontend` | React + TypeScript + Tailwind | Interfaz. |

Flujo: `frontend` → (IPC / `invoke`) → comandos Tauri → `engine`.

En el frontend, `App.tsx` orquesta los pasos; los paneles y piezas de la
interfaz van en `frontend/src/components/` (p. ej. `ReviewOptions`,
`MatrixTable`, `NormLimits`) y los helpers y el estado auxiliar, en
`frontend/src/lib/`.

El motor se mantiene testeable sin interfaz (`cargo test -p consucaribe-engine`),
con un corpus de PDF reales en `muestras/Muestras/`.

## 4. Modelo de datos (motor)

- **`Table`**: una tabla extraída. `source` (nombre del archivo), `page`,
  `pages_end`, `header`, `rows`, `metadata` (pares clave/valor), `is_result`,
  `title`.
- **`TableGroup`**: tablas del mismo tipo apiladas. `signature` (clave =
  encabezado normalizado **+ programa**), `header`, `metadata_keys`,
  `is_result`, `entries` (`metadata` + `row`).
- **`TableConfig` / `TableConfigs`**: configuración por firma. `hidden`,
  `order`, `renames`, `outputs` (una o más salidas con `profile`, `params` y
  `enabled`), `decimal_point` (los informes de ese tipo traen `0.5` en vez de
  `0,5`) y `compose` (apila todas las salidas habilitadas en **una sola hoja**).
  Las salidas reusan el mismo `TableGroup`; cada una crea su hoja y mantiene sus
  bloques apilados, salvo con `compose`, que las junta en una hoja.
- **`PivotParams`** (perfil de matriz): además de las claves de fila/columna y
  los niveles de cabecera, `row_renames` (renombra los **parámetros**, no las
  columnas). Las filas van **siempre** en orden alfabético (por la etiqueta
  renombrada), como el libro modelo.
- **`ProfileBlock`**: un bloque de la hoja consolidada. `title`, `columns`,
  `data_start`, `rows`, `extra_header_rows` (cabecera multinivel), `highlights`
  (rejilla de celdas resaltadas), `limit_columns` (columnas en amarillo),
  `tinted_columns` (muestras en verde), `accent_rows` (filas en dorado, p. ej.
  el valor del índice) y `manual` (celdas escritas a mano; solo para la vista
  previa).
- **`ManualEntry`**: valores escritos a mano para un parámetro. `samples`
  corrige una muestra concreta; `all` + `filled` llena las muestras que no
  traían dato cuando se escribió.
- **`ExtractionSettings`**: ajustes de extracción/consolidación, incluidas las
  `group_rules` (reglas de programa).

## 5. Extracción y agrupación

1. `pdfsink-rs` lee las tablas de cada página (`extract_raw`).
2. `process_raw` aplica los ajustes (mínimos, encabezados repetidos, etc.).
3. `merge_by_signature` fusiona, dentro de un documento, las tablas que comparten
   firma (**encabezado + programa**; p. ej. una tabla partida en varias páginas,
   sin fundir dos programas distintos).
4. `consolidate` agrupa todas las tablas por **firma**.

**Programa**: `program_for(source, metadata, group_rules)` clasifica la muestra
(por `Referencia Cliente` y nombre de archivo) p. ej. `agua_subterranea`,
`agua_superficial`, `agua_escorrentia`, `agua_lixiviado` (salida de la planta de
osmosis), `agua_colector` o `biogas` (informes de biogás de las chimeneas). La
firma del grupo es **encabezado + programa**, de modo que
dos tablas con el mismo encabezado pero de programas distintos **no se mezclan**
(y la configuración de columnas/perfil es por programa).

## 6. Perfiles de consolidación

Registro en `engine::profiles`, dividido en módulos por responsabilidad:

- `mod.rs`: tipos compartidos (config, `ProfileBlock`, `LimitEntry`…), el
  registro y `build_profile`.
- `pivot.rs`: el perfil `pivote` y sus utilidades (armado de la matriz).
- `limits.rs`: normas de calidad y la maquinaria de límites.
- `wqi.rs`: los índices BC WQI y CCME WQI.
- `indices.rs`: los índices ICOMO, ICOSUS e ICA.

- `ProfileInfo` + `ProfileStatus` (activo/archivado).
- Cada perfil es una función nativa en Rust (`ProfileDef.imp: NativeFn`).
- `build_profile(group, config, settings)` construye los bloques; si el `id` no
  existe, cae al perfil por defecto.

Perfiles actuales:

| id | Nombre | Qué genera |
|---|---|---|
| `default` | Lista de mediciones | Formato largo: una fila por medición con procedencia. |
| `pivote` | Tabla comparativa | Matriz variable × muestra, cabecera multinivel; orden por claves o manual. Base de `bc_wqi` y de los índices; en aguas superficiales es la matriz de parámetros. Con `show_limits` añade la columna «Límite» del Decreto 1076 y resalta lo que no cumple. |
| `bc_wqi` | Índice BC WQI | Informe: matrices (todos/restricción/incumplimiento) + resumen + cálculo del índice. |
| `ccme_wqi` | Índice CCME WQI | Informe: matrices (todos/restricción) + excursiones + cálculo del índice (fórmula estándar). |
| `icomo` | Índice ICOMO | Informe autocontenido: la matriz + contaminación por materia orgánica (Ramírez & Viña): subíndices de DBO5, coliformes totales y oxígeno disuelto, el índice y su clasificación. Un valor por muestra. |
| `icosus` | Índice ICOSUS | Informe autocontenido: la matriz + contaminación por sólidos suspendidos (Ramírez & Viña): SST, el índice y su clasificación. Un valor por muestra. |
| `ica` | Índice ICA (IDEAM) | Informe autocontenido: la matriz + calidad del agua en corrientes superficiales (IDEAM): subíndices de OD, SST, DQO, CE y pH, el índice y su clasificación. Un valor por muestra. |
| `biogas` | Biogás: matriz y emisiones GEI | Informe de biogás: la tabla por punto de monitoreo (chimenea) en las filas y, si trae las concentraciones en masa (mg/m³), el cálculo de emisiones GEI (`CARGA = gas × caudal / 1e6` en Kg/h → Kg/d → Ton/año; `GEI = CO2(Ton/año) + 28 × CH4(Ton/año)`), con fila TOTAL. La tabla en % solo escribe la matriz. |

Todos los informes (`bc_wqi`, `ccme_wqi`, `icomo`, `icosus`, `ica`) son
**autocontenidos**: traen delante la matriz de parámetros. Al **componer** varias
salidas en una hoja, el bloque-matriz (marcado con `dedup_key = "matriz"`) se
escribe **una sola vez**, así que marcar ICOMO e ICOSUS da matriz + ICOMO + ICOSUS
sin repetirla, como el libro modelo.

Cada perfil declara los **programas** (`ProfileInfo.programs`) en los que se
**activa solo** al ver un grupo nuevo (p. ej. `biogas` → `biogas`, `bc_wqi` →
`agua_subterranea`); la interfaz marca esos perfiles sin que haya que elegirlos.
Si el programa no tiene perfiles propios, el grupo queda con `default`.

`params` sobrescribe el comportamiento; si faltan, hay **detección automática**
(fila = `VARIABLE/PARÁMETRO`, valor = `RESULTADO`, columnas por `Código Muestra`,
cabecera = fecha del nombre + metadatos).

### Límites legales (`pivote`, `bc_wqi` y `ccme_wqi`)

La norma y sus ajustes viven en **`LimitParams`**, configuración compartida: la
usan igual el pivote y los índices WQI.

Los límites vienen de dos clases de normas. El registro (`list_norms`) tiene:

- **Uso del agua** (Decreto 1076): **agrícola/riego** (art. 2.2.3.3.9.5, pág.
  241; es la del libro modelo y la que está en el código como `default_limits`)
  y **pecuario** (art. 2.2.3.3.9.6, pág. 242).
- **Lixiviado**: **vertimiento a cuerpo de agua — relleno sanitario** (Res. 631
  de 2015, art. 14, columna «Tratamiento y disposición de residuos»),
  **vertimiento a cuerpo de agua — otras actividades** (Res. 631, art. 15,
  categoría «Otros») y **reúso en riego agrícola** (Decreto 1076 art. 2.2.3.3.9.5
  + los criterios adicionales de la Res. 1256 de 2021, art. 5).

La norma se elige por salida (`params.norm`). El pivote puede mostrar **varias
columnas «Límite»** a la vez (`params.limit_norms`, una por norma, p. ej.
vertimiento y reúso). El CCME WQI añade a la norma agrícola coliformes fecales y
totales, consumo de permanganato y nitrato, como el libro modelo.

Cada norma se puede **ajustar a mano** (`params.limits`, un mapa **por norma**):
un cambio solo afecta a esa norma y a esa tabla; vaciar las dos cotas devuelve
el valor del decreto. Cambiar de norma no mezcla los ajustes. Cada fila de la
matriz se empareja con su límite así:

- **Sin importar lo que no cambia el significado**: tildes, mayúsculas, marcas
  de nota (`**pH`), texto entre paréntesis, puntuación y orden de las palabras.
- **Nombres alternativos** por límite (`ALUMINIO` por `ALUMINIO TOTAL`, etc.).
- **Parecidos, solo sugeridos**: si un límite no tiene dato y hay un nombre a
  una letra de distancia, la app pregunta "¿Es «X»?". Nunca empareja sola:
  NITRATO y NITRITO están a una letra. La respuesta se recuerda (`aliases` /
  `rejected` en `params`).

En la norma agrícola el boro incumple solo por encima de 4,0 (el decreto da un
rango de máximos, 0,3 a 4,0). Por debajo de un mínimo (pH), el incumplimiento es
`1 − valor/mínimo`.

### CCME WQI

Fórmula estándar: `F1 = parámetros que fallan / medidos × 100` (alcance),
`F2 = ensayos que fallan / realizados × 100` (frecuencia), excursión de cada
ensayo que falla `= valor/máximo − 1` (o `mínimo/valor − 1`),
`NSE = Σ excursiones / ensayos realizados`, `F3 = NSE / (0,01·NSE + 0,01)`
(amplitud) e `índice = 100 − √(F1² + F2² + F3²) / 1,732`. Clasificación:
≥95 excelente, ≥80 bueno, ≥65 regular, ≥45 en el límite, menos: pobre.

El libro modelo (`SUBT_2026_1`) se aparta de la fórmula en dos puntos, que la
app **no** reproduce: en el cálculo final usa F2 sin multiplicar por 100, y en
F3 suma los *promedios* de excursión de cada parámetro en vez de todas las
excursiones. Con sus datos da 71,49; la fórmula estándar da 45,96.

### ICOMO e ICOSUS (Ramírez & Viña, 1998)

Índices de contaminación acuática para **aguas superficiales**, con **un valor
por muestra** (no uno por período como los WQI). Reutilizan la matriz del pivote
y toman de ella las variables necesarias:

- **ICOMO** (materia orgánica) `= (IDBO + ICT + IOx) / 3`, con
  `IDBO = −0,05 + 0,7·log10(DBO5)`,
  `ICT = 0 si CT<500; 1 si CT>20000; si no −1,44 + 0,56·log10(CT)` (coliformes
  totales) e
  `IOx = 1 − 0,01·OD%` (si `OD%>100`, `0,01·OD% − 1`), con
  `OD% = OD·100/8` (saturación con Cp = 8 mg/L, como el libro modelo).
- **ICOSUS** (sólidos suspendidos) `= −0,02 + 0,003·SST`.
- Todos los índices y subíndices se **recortan a 0–1** (la escala del índice):
  si el valor crudo se sale, se muestra el extremo y se añade «(recortado)».
  Dentro de rango se reproduce el libro tal cual (p. ej. ICOSUS 0,265 con
  SST 95).
- **Clasificación** (más alto = peor): 0–0,2 muy buena, 0,2–0,4 buena,
  0,4–0,6 regular, 0,6–0,8 mala, 0,8–1 pésima.

Validado contra la hoja `9.1.A_MaLUNA_3` del libro modelo (The surface-water point The surface-water point).
El libro recorta el ICOSUS a 0–1 en la hoja de escorrentía pero no en la de
The surface-water point; la app recorta siempre (ver arriba).

### ICA (IDEAM)

Índice de calidad del agua en **corrientes superficiales** (aguas de escorrentía
del relleno), con **un valor por muestra**. Cinco variables, peso 0,20 cada una,
`ICA = 0,20·(IOD + ISST + IDQO + ICE + IpH)`:

- **IOD** `= 0,01·PSOD` (si `PSOD ≤ 100`; si no `2 − 0,01·PSOD`), con
  `PSOD = OD·100/Cp`.
- **ISST** `= 1 − (−0,02 + 0,003·SST)`; `SST ≤ 4,5 → 1`; `SST ≥ 320 → 0`.
- **IDQO**: ≤20 → 0,91; ≤25 → 0,71; ≤40 → 0,51; ≤80 → 0,26; >80 → 0,125.
- **ICE** `= 1 − 10^(−3,26 + 1,34·log10(CE))`.
- **IpH**: <4 → 0,1; 4–7 → `0,02628419·e^(0,520025·pH)`; 7–8 → 1;
  8–11 → `e^((pH−8)·(−0,5187742))`; >11 → 0,1.
- **Clasificación** (más alto = mejor): 0,91–1 bueno, 0,71–0,90 aceptable,
  0,51–0,70 regular, 0,26–0,50 malo, 0–0,25 muy malo.

Fórmulas de la **hoja metodológica oficial del IDEAM** (ICA v1.4); el Anexo 4
las traía mal en pH y en la conductividad (−3,24 en vez de −3,26). El **Cp**
(oxígeno de saturación) no lo define el IDEAM; de momento se usa la constante
**8 mg/L**, como el ICOMO. Los subíndices también se recortan a 0–1 con la marca
«(recortado)».

En los informes de escorrentía el **oxígeno disuelto, la conductividad y el pH
vienen como "información de campo"** en el texto, no como filas de la tabla. El
extractor (`field_measurements`) los lee de esa línea y los añade como filas si
no están ya como variable, para que el ICA (y cualquier perfil) los vea.

### Como el libro modelo: un solo grupo, orden y color

- **Variantes de encabezado**: el laboratorio entrega el mismo tipo de tabla
  con dos juegos de nombres (`VARIABLE`/`MÉTODO`/`TECNICA` y
  `DESCRIPCIÓN`/`MÉTODO REFERENCIA`/`MÉTODO ANALÍTICO`, este último en los
  pozos The reference sample). `canonical_header` los trata como el mismo tipo, así que los
  pozos del relleno y los The reference sample van en **una sola matriz y un solo índice**,
  como en las hojas `BC_WQI` y `CCME WQI` del libro. Solo vale el encabezado
  completo; la hoja de cada informe conserva sus nombres originales.
- **Parámetros en orden alfabético** en las matrices de los índices (sin
  contar `**`, tildes ni mayúsculas).
- **Pozos The reference sample en verde claro** y, por defecto, después de los demás. Se
  reconocen por el texto `The reference sample` en `Referencia Cliente` o en el nombre del
  archivo (`TINTED_SAMPLES`).

### Resultados «menor que» por encima del límite

Un `<0,50` frente a un límite de 0,2 no dice si el agua cumple: el laboratorio
no mide tan bajo. Es **no concluyente**: **no entra en el cálculo del índice**
(ni como ensayo realizado ni como incumplimiento) y **se señala**: la celda va
en naranja en la app y en el Excel, con una nota al pie de la tabla. Además, el
índice añade un bloque **«Resultados no concluyentes (no cuentan en el
índice)»** con el parámetro, el límite de detección reportado, el límite legal,
cuántas mediciones son y en qué muestras. El título y la nota al pie explican el
criterio. Un `<X` con `X` **por debajo** del límite legal sí es concluyente
(cumple) y cuenta como un ensayo normal.

### Mediciones de otro informe para la misma muestra

Algunos parámetros los mide otro laboratorio en un informe aparte (el
molibdeno). Ese informe titula la columna del resultado con la muestra
(`…Pozo 1/Código: 441542`): al extraerlo, la columna queda como `Resultado` y
la muestra pasa a los metadatos (`Referencia Cliente`, `Código Muestra`), de
modo que todos esos informes forman un solo tipo de tabla.

Al armar una matriz, `supplement_values` busca en los demás tipos de tabla
filas con el mismo `Código Muestra` y la app las pasa al perfil
(`params.supplement`). Solo **llenan celdas vacías**: nunca reemplazan un valor
del informe principal, y un valor corregido a mano gana sobre ellas. Ocultar el
grupo de molibdeno solo evita generar su propia hoja; sus mediciones siguen
disponibles para los índices. Sí se respetan los informes y filas que se oculten
individualmente como datos de entrada.

### Valores escritos a mano

Los perfiles de matriz (el `pivote`, los dos WQI y los índices ICOMO, ICOSUS e
ICA) admiten valores que no salen del PDF. Se guardan **en el proyecto** y son de
dos clases:

- **Corrección de una celda** (doble clic): arregla un valor mal leído. Se
  aplica a las tablas del informe al abrir el proyecto, así que la hoja del
  informe, la lista, la matriz y el índice muestran el mismo número.
- **Llenar una fila** sin dato (p. ej. Molibdeno, que mide otro laboratorio):
  vale para las muestras que había al escribirlo. Las que llegan después quedan
  vacías y la app lo avisa. No va a la hoja del informe: no está en ese PDF.

Los límites sin dato se listan al final de la primera tabla **solo en la
app**; en el Excel no se distingue lo escrito a mano.

## 7. Proyectos (acumulación en el tiempo)

Cada proyecto vive en `<app_data>/projects/<id>/`:

- `project.json`: id, nombre, ruta del `.xlsx` de salida, fechas.
- `sources/`: **copia** de los PDF (no se depende de los originales).
- `cache.json`: `version` + huella de ajustes + hash por fuente + tablas de
  **todas** las fuentes. La deduplicación se aplica al leer, y una fuente que
  no se pudo leer queda anotada con su motivo en vez de bloquear el proyecto.
- `manual.json`: valores escritos a mano, por tipo de tabla.
- `selection.json`: lo que se desmarcó (tablas, consolidados y filas), con
  claves que no dependen de la posición.

Operaciones:

- **Añadir lote**: copia los PDF, re-extrae solo lo nuevo o cambiado, deduplica
  por `Código Muestra` **y tipo de tabla** (gana el último; el informe de otro
  laboratorio para la misma muestra no es un duplicado) y guarda el cache. Los que no aportan
  tablas (ilegibles, duplicados, sin tablas) quedan en la lista con su motivo.
- **Quitar informe**: borra la copia y reconstruye el cache.
- **Borrar proyecto**: elimina toda la carpeta; el `.xlsx` no se toca.
- **Export**: regenera el libro completo desde lo acumulado (a un temporal que
  reemplaza al anterior) y deja el `.xlsx` de **solo lectura** (editar obliga a
  guardar como copia).

La huella del cache solo incluye los ajustes que cambian las tablas extraídas;
los de vista (números, metadatos, filtro de resultados) no obligan a re-extraer.

La configuración (columnas, perfiles, ajustes) es **global**, compartida entre
proyectos; ver §10. Hoy cada informe (p. ej. un trimestre) es un proyecto; el
informe anual está pendiente (ver backlog).

## 8. Exportación a Excel

- Modos: **una hoja por informe** y/o **hojas consolidadas** (o un archivo con
  ambas, o **dos archivos separados**).
- Un grupo consolidado puede producir varias hojas (p. ej. BC WQI y CCME WQI).
  El usuario elige cuáles incluir y puede previsualizar cada salida.
- Con **una sola hoja** (`compose`), las salidas del grupo se apilan en una
  misma hoja (matriz + índices), como el libro modelo; en la interfaz es la
  casilla «Una sola hoja (matriz + índices)». El bloque-matriz que comparten las
  salidas se escribe **una sola vez** (`dedup_key`).
- Hoja `Indice` con la lista de hojas.
- Tres filas en blanco entre una tabla y la siguiente dentro de una hoja.
- Formato de las hojas de bloques: margen superior/izquierdo, cabeceras en
  negrita con fondo, primera columna (etiquetas) en negrita, **amarillo** para
  la columna de límite, **rojo** para los valores que superan el límite y
  **naranja** para los «menor que» no concluyentes (fuera del cálculo) y
  **verde claro** para las columnas de los pozos The reference sample.

## 9. Interfaz

- **Proyectos**: lista, crear (nombre + ruta `.xlsx`), abrir, eliminar.
- **Añadir lote**: elegir/arrastrar PDF; avisa de los que ya estaban (no se
  reanalizan).
- **Revisión**: dos vistas —*Por archivo* y *Consolidado*— con estado de
  selección independiente. La lista de consolidados se agrupa por **programa**.
- **Vista previa**: tabla larga (perfil `default`) o matriz/informe
  (`MatrixTable`) con orden por claves y arrastre. En las matrices, doble clic
  en un valor lo corrige; las celdas escritas a mano llevan un borde azul y la
  nota bajo el nombre del parámetro dice qué se escribió, con su "Quitar".
- **Números con punto decimal**: casilla por tipo de tabla para los informes
  que escriben `0.5`; se convierten a coma al leerlos.
- Selector de **Tamaño** para agrandar la interfaz.

## 10. Persistencia

- `<app_data>/settings.json`: lo compartido por todos los proyectos (ajustes de
  extracción, escala, modo de exportación y configuración por firma). La
  primera vez se migra lo que hubiera en `localStorage`.
- `<app_data>/projects/<id>/`: lo propio de cada proyecto (fuentes, cache,
  metadata, valores a mano y lo desmarcado).

Regla: en `settings.json` solo van **ajustes**; los datos van al proyecto.

## 11. Extensiones y roadmap

- **Informe anual** que reúna los proyectos trimestrales (por definir).
- Otros cálculos derivados (sumas/medias, umbrales, conteos).
- **Composición lado a lado** de varios **grupos** distintos en una hoja
  (`9.2_AGUA SUBT_3`, `9.3A`); la composición de las salidas de un mismo grupo ya
  existe (`compose`).
- Hojas **catálogo/cronograma** (`X_1`/`X_2`) desde el Decreto 1076.
- **Editor de `params`** y de **reglas de programa**.
- Más perfiles por programa a medida que lleguen informes de muestra.

## 12. Decisiones

- [ADR 0001 — Proyectos acumulativos](./decisiones/0001-proyectos-acumulativos.md).

## Glosario

- **Firma**: clave de un tipo de tabla = encabezado normalizado + programa.
- **Programa**: clasificación de la muestra (agua subterránea, superficial…).
- **Bloque**: una tabla dentro de una hoja consolidada.
- **Perfil**: cómo se construye la hoja consolidada de un tipo de tabla.
