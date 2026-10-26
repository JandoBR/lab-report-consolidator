# Backlog

Estado de ideas y trabajo pendiente. La arquitectura está en
[docs/diseno.md](./diseno.md), lo ya hecho en
[docs/implementation-log.md](./implementation-log.md) y las decisiones en
[docs/decisiones/](./decisiones/).

## Pendiente

### Proyectos acumulativos (ADR 0001)

Decisión pivotal (ver [docs/decisiones/0001-proyectos-acumulativos.md](./decisiones/0001-proyectos-acumulativos.md)).

- [x] Motor: `Deserialize` en `Table`; `column_sort`/`column_order` del pivote.
- [x] Backend de proyectos: almacén en datos de la app, copia de PDF,
      acumulación con dedup por `Código Muestra`, export regenerado y salida de
      solo lectura.
- [x] Frontend: pantalla de proyectos y "Añadir lote".
- [x] UI para el **orden de columnas** de la matriz (claves de orden + arrastrar
      para fijar orden manual).

### Informe anual (por definir)

Se construyó y se retiró (octubre de 2026) antes de usarse: todavía no se ha
hecho un informe anual con la app y no se sabe qué forma tiene. Retomar cuando
haya uno real como referencia. Lo que se sabe:

- Hoy cada informe (trimestral) es **un proyecto**. El anual reúne los de los
  cuatro trimestres.
- **Idea**: al crear el proyecto, una casilla "Este es un informe anual" que
  deja elegir qué proyectos incluye. Solo un anual puede incluir otros; un anual
  no incluye a otro anual; la casilla no cambia después, pero la lista de
  incluidos sí.
- Los informes de los proyectos incluidos se leerían **en vivo**, sin copiar los
  PDF, cada uno rotulado con su proyecto y sin poder quitarse desde el anual.
  Una muestra repetida se cuenta una sola vez. Borrar un proyecto incluido debe
  avisar qué anual lo usa.
- Los **valores escritos a mano** (`manual.json` de cada proyecto) vendrían con
  su trimestre.

Preguntas abiertas (las que frenaron el diseño):

- [ ] ¿Dónde se guarda una corrección hecha desde el anual sobre un informe de
      un trimestre? Guardarla solo en el anual deja dos copias del mismo número
      que pueden no coincidir (el Excel modelo tiene ese problema: aluminio
      18076 en una tabla y 18,076 en otra). La alternativa es guardarla en el
      proyecto dueño del informe y avisar que su Excel no cambia hasta
      exportarlo de nuevo.
- [ ] ¿Se puede "llenar toda la fila" desde el anual? Cada trimestre tiene su
      propio valor (p. ej. Molibdeno), así que un valor para los cuatro es un
      mal valor por defecto. Lo más simple: en el anual no se llena la fila; se
      hace en el trimestre.
- [ ] ¿Un anual puede tener PDF propios, o es siempre solo la suma de los
      trimestres? Si es lo segundo, varias reglas se simplifican.
- [ ] ¿El informe anual tiene hojas o cálculos distintos de los trimestrales?

### Distribución

- [ ] **Mantener el `nixpkgs` del flake alineado con el del sistema.** Si el
      sistema avanza (Mesa/WebKit) y la app queda en un pin viejo, el stack
      gráfico se desajusta y WebKit aborta con `EGL_BAD_PARAMETER`. Al
      actualizar el sistema: `nix flake update nixpkgs` en este repo.
      Alternativa robusta: integrar este flake como input del flake del sistema
      para que ambos sigan el mismo `nixpkgs`.
- [ ] Probar `nix build .#default` (paquete Linux/Tauri completo) y añadirlo a
      la configuración declarativa de NixOS. El flake ya expone
      `packages.<system>.consucaribe` + `frontend`.
- [ ] Verificar de punta a punta el CI de Windows en el runner de Forgejo
      (job único, cross `x86_64-pc-windows-gnu`, instalador NSIS).
- [ ] Comprobar el instalador NSIS en una máquina Windows real (upgrade in
      place sobre una instalación previa; sin desinstalar).

### Perfiles de consolidación (Fase 2)

Perfiles predefinidos en el motor, asignados por firma (encabezado + programa).
Hecho:

- [x] **Vista previa consciente del perfil**: `get_group` devuelve los bloques y
      la UI muestra la matriz/informe (`MatrixTable`).
- [x] **Pivote/ancho genérico**: filas = variable, columnas = muestra, cabecera
      multinivel y detección automática sin `params`. Orden por claves y manual.
- [x] **Perfil `bc_wqi`**: matrices (todos / restricción / incumplimiento) +
      resumen + cálculo `F1/F2/F3`, con límites del Decreto 1076 incorporados y
      sobrescribibles. Columna de límite en amarillo y valores excedidos en rojo.

Falta:

- [x] **Perfil `ccme_wqi`** (fórmula estándar F1/F2/F3).
- [x] **Varias hojas por tipo de tabla**: generar más de un perfil sobre el
      mismo grupo (p. ej. BC WQI y CCME WQI), con selector simple por casillas y
      vista previa de cada salida.
- [ ] Confirmar con el usuario las dos diferencias entre el CCME WQI del libro
      modelo y la fórmula estándar (ver `diseno.md` §6): la app usa la estándar.
- [ ] Otros cálculos (sumas/medias, umbrales, conteos, marcado), como tablas
      derivadas.
- [ ] **Composición de hojas**: combinar varios grupos y/o bloques **lado a
      lado** (necesario para `9.2_AGUA SUBT_3`, `9.3A EMISION DE GASES 3`).
- [ ] **Editor de `params`** por perfil definido (columnas clave, orden…). Los
      **límites** del `bc_wqi`/`ccme_wqi` ya se pueden ajustar a mano y elegir
      norma (agrícola/pecuario); falta el resto de `params`.
- [x] **Tabla comparativa** (`pivote`) reactivada (2026-10-10): es la matriz de
      parámetros que usan las aguas superficiales (The surface-water point, escorrentía) y la base
      de los índices. Antes estaba archivada y no se podía marcar, así que la
      matriz completa nunca se generaba. El laboratorio puede no marcarla
      (`bc_wqi` ya incluye la matriz).
- [ ] Confirmar el **límite de boro**: hoy se usa `0,3 - 4,0` (solo incumple lo
      que supera 4,0) como en el informe modelo; el usuario lo confirmará.
- [x] **Lixiviado (9.4)**: el programa `agua_lixiviado` (salida de la planta de
      osmosis) y las normas de vertimiento (Res. 631/15 arts. 14 y 15) y de
      reúso (Decreto 1076 + Res. 1256/21 art. 5) están hechos. Falta confirmar
      con el cliente las diferencias del archivo de restricciones (ver
      `implementation-log.md`, 2026-10-11).
- [ ] Definir la tanda de perfiles reales. Por ahora sólo `BC_WQI` (agua
      subterránea/laboratorio), el pivote de lixiviado y el de **biogás**
      (`biogas`). Para el resto (9.1.A,
      9.1.B, 9.2, 9.3B, 9.3C, 9.5, 9.6, 9.7, 9.8, 9.9) **faltan informes de
      muestra**: sin ver sus encabezados/metadatos no se pueden fijar los
      `params`.
- [ ] Confirmar el papel de las hojas `X_1` (catálogo de parámetros) y `X_2`
      (cronograma): parecen material de referencia, no tablas de resultados.
- [x] **Activar solos los perfiles** según el programa del grupo (2026-10-18):
      cada perfil declara sus programas (`ProfileInfo.programs`) y la interfaz
      los marca al ver un grupo nuevo: `agua_subterranea` → BC/CCME WQI,
      `agua_superficial` → ICOMO/ICOSUS, `agua_escorrentia` → ICOMO/ICOSUS/ICA,
      `agua_lixiviado` y `agua_colector` → pivote, `biogas` → biogás. Los índices
      ya traen la matriz, así que no se marca el pivote aparte. (Supuestos por
      confirmar: los pozos no llevan ICOMO/ICOSUS y el colector solo la matriz.)
- [ ] **Clasificar el programa por nombre y por firma** (híbrido, 2026-10-18):
      `program_for` mira sólo la `Referencia Cliente` y el nombre del archivo, así
      que un informe de biogás sin la palabra «biogás» no se clasifica. La firma
      de la tabla (las columnas de biogás) podría servir de respaldo.
- [ ] **Editor de reglas de programa** en los ajustes: hoy las reglas
      (`group_rules`) vienen incorporadas (pozo → agua_subterranea; the surface-water point /
      the surface-water point → agua_superficial; the stream → agua_escorrentia; osmosis →
      agua_lixiviado; colector → agua_colector; biogas → biogas) y no se pueden
      editar desde la interfaz. La interfaz ya no las guarda ni las envía, para
      que un cambio en las incorporadas aplique sin reabrir ajustes.

### Motor / extracción

- [x] **Unidades del biogás por forma, no por lista** (2026-10-18): el cálculo GEI
      reconoce `mg/Nm3`, `mg/m³` y los espacios sueltos del PDF, no sólo `mg/m3`.
- [ ] Reglas por columna más allá de ocultar/renombrar/reordenar: normalizar
      unidades, combinar columnas, forzar tipos, etc.
- [ ] Encabezados de varias filas: hoy solo se conserva la fila superior; las
      filas de subencabezado pueden quedar como filas de datos.

### Aplicación

- [x] Ajustes compartidos fuera de `localStorage`: ahora en
      `<app_data>/settings.json`.
- [ ] Un PDF con varias muestras atribuiría todas las filas a la primera
      (`merge_by_signature` conserva los metadatos de la primera tabla). Ya no
      funde **programas distintos** (2026-10-10), pero varias muestras del mismo
      programa en un solo PDF siguen sin separarse. No se ha visto ningún informe
      así.
- [ ] Valorar más accesos rápidos en la revisión (p. ej. abrir el PDF desde la
      cabecera del archivo ya está con doble clic).
- [ ] **Virtualizar la lista de la izquierda** (Por archivo / Consolidado) si
      algún día hay **miles** de filas a la vez (p. ej. cientos de informes en un
      proyecto anual). Hoy basta con plegar archivos/secciones, buscador y filas
      compactas (2026-10-11). Virtualizar (`@tanstack/react-virtual`) renderiza
      solo lo visible, pero **pierde el Ctrl+F** del navegador, complica las
      alturas variables (tarjetas plegadas/abiertas) y los encabezados fijos; no
      se adopta todavía.

### Informes oficiales de un solo parámetro (ChemiLab `R …`)

Son informes por parámetro (p. ej. `R 433259 … 443723`: Mercurio Total). **No
traen la línea de "información de campo"** (pH, conductividad, oxígeno,
temperatura), así que no sirven para el ICA; no es un fallo de extracción, el
contenido no está. Los informes `2026-04-22 The stream …` sí lo traen y de ahí sale
el ICA.

- [ ] Los `R …` de The stream sí traen **mercurio**, que falta en el informe
      principal. Hoy no entran como mediciones suplementarias porque no se
      captura el `Código Muestra`: la columna del resultado se titula
      `The stream 100m Aguas Abajo / 443723` (sin la palabra "Código") y el código
      vive en otra tabla (`N° Muestra / Código Interno / Identificación
      Cliente`). Decidir si se extrae para que suplementen (útil para BC/CCME
      WQI; al ICA no lo cambia). Ojo: ampliar `sample_header_re` a
      "Nombre / NNNNNN" puede dar falsos positivos con encabezados que terminan
      en 3+ dígitos; la vía segura es leer `Identificación Cliente`.

### Hallazgos menores de la revisión (2026-10-08)

Sin impacto visto en los corpus actuales; anotados por si reaparecen.

- [ ] `BcWqiSummary` en `frontend/src/lib/types.ts` no declara `below_detection`
      (el backend sí lo manda): drift de tipos, sin efecto en runtime.
- [ ] `ensure_gschemas` (Linux) solo escribe `gschemas.compiled` si no existe;
      tras actualizar, el esquema puede quedar viejo. Sobrescribir si cambió.
- [ ] `pickOutputPath` usa la fecha UTC (`toISOString`) en el nombre por
      defecto: puede ir un día atrás/adelante según la zona horaria.
- [ ] `natural_cmp` compara byte a byte; el orden con tildes/ñ puede ser raro.
- [ ] Las filas de cabecera multinivel con un código numérico (p. ej. `441542`)
      se muestran como número en la vista previa.
- [ ] `add_field_measurements`: si una tabla de resultados tiene columna de
      variable pero ninguna de resultado, las mediciones de campo van a la
      última columna (podría ser ajena). Solo con encabezados atípicos.
- [ ] `single_label`: una fila de datos con una sola celda de texto (no
      numérica) se toma como rótulo de sección y se descarta (posible pérdida
      de datos en tablas raras).
- [ ] `field_measurements` exige el ancla exacta "de campo:"; sin los dos
      puntos, no lee nada.
- [ ] `parse_numbers` no convierte valores con prefijo `≤`/`≥` (el cálculo del
      índice sí los entiende): quedan como texto en el Excel.
- [ ] `drop_running_headers` usa una huella con los dígitos reemplazados por
      `#`: en teoría podría descartar tablas legítimas repetidas con el mismo
      patrón (no visto).
- [ ] `state.cancel` es una bandera compartida entre trabajos: dos aperturas
      simultáneas podrían cancelarse entre sí (la interfaz lo evita).
- [x] `export_all` no aplicaba suplementos ni valores a mano a
      `icomo`/`icosus`/`ica`; ahora `is_matrix_profile` los incluye (2026-10-10).
- [ ] `dot_to_comma` se aplica a todas las celdas (incluidos identificadores)
      cuando el tipo está marcado como "números con punto decimal".

## Evaluado, no adoptado

- **Laya (modelo de decisión System 1, Apache-2.0)**: resolvería clasificación
  de textos, no la extracción determinista de tablas que necesita la app.
  Añadiría ~600 MB de pesos, un runtime de inferencia, dependencia de
  fine-tuning por dominio y pérdida de determinismo. No se adopta.

## Descartado (decisión tomada)

- Presets de configuración.
- Divisores de columna.
- Exportación por tabla individual.
- Empaquetado Flatpak (se prefiere la instalación declarativa vía flake Nix).

## Documentación

- [x] Documento de diseño/arquitectura: [diseno.md](./diseno.md).
- [x] Registro de implementación: [implementation-log.md](./implementation-log.md).
- [x] Decisiones de arquitectura: [decisiones/](./decisiones/).

## Hecho recientemente

- [x] Proyectos acumulativos (ADR 0001): copia de PDF, dedup por `Código
      Muestra`, export regenerado y salida de solo lectura.
- [x] Abrir el PDF de origen en proyectos (`open_source`).
- [x] Tamaño en la primera vista; aviso de informes ya agregados.
- [x] Exportación por casillas, con opción de **archivos separados**.
- [x] Agrupación de consolidados por **programa**.
- [x] `bc_wqi`: 5 bloques + columna de límite (amarillo) y excedidos (rojo).
- [x] Botón "Analizar los archivos" siempre visible (panel lateral fijo).
- [x] Doble clic en la revisión para abrir el PDF de origen.
- [x] Estado de selección/preview independiente para "Por archivo" y
      "Consolidado".
- [x] Al anexar a un Excel existente se amplía el `Indice` en vez de
      descartarlo.
- [x] Mecanismo de perfiles de consolidación (Fase 1): registro activo/archivado,
      perfil `default`, DSL de pasos y selector por firma.
