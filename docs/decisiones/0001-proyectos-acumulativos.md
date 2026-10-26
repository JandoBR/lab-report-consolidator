# ADR 0001 — Proyectos acumulativos (decisión pivotal)

- **Fecha:** 2026-10-02
- **Estado:** Aceptada (pendiente de implementar)
- **Impacto:** alto — cambia el modelo de uso de la app (de un flujo efímero de
  una sola pasada a un flujo con **proyectos** que acumulan información en el
  tiempo).
- **Revertir:** esta decisión **no cambia código todavía**. Revertir = descartar
  este documento y no implementar las fases descritas. Una vez implementado, el
  punto de retorno es el commit que introduce `docs/decisiones/0001-proyectos-acumulativos.md`.

## Contexto

Los informes PDF que alimentan las tablas consolidadas **llegan a lo largo del
tiempo**. Hoy la app es de una sola pasada: se eligen los PDF, se analiza, se
revisa y se exporta a un `.xlsx`. Si se vuelve a exportar con un lote nuevo:

- El `default` **anexa hojas** y crea duplicados (con sufijos `-2`, `-3`) en vez
  de crecer la tabla.
- El perfil de matriz (pivote) no se actualiza: se genera una hoja nueva.
- No hay forma de construir la tabla **sin tener todos los PDF** y completarla
  después.
- Regenerar el libro completo borraría cualquier edición manual del `.xlsx`
  (el usuario confirmó que **no** edita a mano la salida, pero la app no lo
  garantizaba).

Además se pidió poder **ajustar el orden de las columnas** de la matriz.

## Decisión

1. **Modelo de proyectos.** La app pasa a trabajar por **proyecto**, almacenado
   en el directorio de datos de la app:
   `<app_data>/projects/<id>/`, con:
   - `project.json` — nombre, ruta del `.xlsx` de salida, fechas.
   - `sources/` — **copia** de los PDF (no dependemos de los originales).
   - `cache.json` — tablas extraídas acumuladas (`fingerprint` de ajustes +
     fuentes; si cambia, se re-extrae desde `sources/`).

2. **Acumulación.** Al "Añadir lote": copiar los PDF, extraer solo lo nuevo o
   cambiado, unir al acumulado y **deduplicar por `Código Muestra`** (gana el
   último / sobrescribe). Re-analizar el mismo informe es idempotente.

3. **Export = regenerar el libro completo** desde lo acumulado
   (`append_if_exists = false`). Sin duplicados. Aplica igual a `default` (hojas
   por archivo) y a los perfiles. La app es dueña del archivo de salida.

4. **Salida de solo lectura.** Tras cada export, el `.xlsx` se marca como
   **solo lectura** a nivel de sistema de archivos (`Permissions::set_readonly`).
   La app escribe a un temporal, reemplaza el destino (quitando antes el atributo
   en Windows) y vuelve a marcarlo. Así, editar obliga a "Guardar como" una
   copia y el archivo del proyecto queda intacto. Es una **barrera blanda**
   (se puede quitar), suficiente para un usuario único; anula el riesgo de perder
   ediciones manuales por una reescritura.

5. **Configuración global.** Columnas, perfiles y ajustes siguen en
   `localStorage` (por firma/programa), como hoy; no es por proyecto.

6. **Orden de columnas de la matriz.** `PivotParams` gana `column_sort` (claves,
   comparación natural, p. ej. `SITIO`/`FECHA`) y `column_order` (override manual
   por id), editable arrastrando en la vista previa.

## Alternativas consideradas y por qué no

- **Mantener el flujo de una sola pasada (actual):** no resuelve la llegada por
  lotes ni evita duplicados. Descartada.
- **Sidecar junto al `.xlsx`** en vez del directorio de datos: descartada por el
  usuario (prefiere la carpeta del proyecto en datos de la app).
- **Registro oculto dentro del libro** (hoja tipo `Indice`): más frágil
  (reescribir celdas/ocultar hojas con `umya`) y mezcla datos con presentación.
  Descartada.
- **Anexar hojas de perfil en vez de regenerar:** con un proyecto que ya
  acumula todo, anexar duplica muestras. Descartada.
- **Protección de Excel** (proteger celdas/hoja): no impide que la app reescriba
  y se desprotege sin contraseña. Descartada a favor de solo lectura del archivo.
- **No proteger la salida:** el usuario confirmó que no edita a mano, pero se
  prefirió la red de seguridad de solo lectura. Descartada.

## Consecuencias

- Cambia la UX: pantalla de proyectos (crear/abrir) y "Añadir lote" dentro del
  proyecto.
- El motor necesita `Deserialize` en `Table` (persistir la extracción).
- Nuevos comandos Tauri y un módulo `project.rs`; el proyecto abierto se carga
  como el `Job` activo, así `get_group`/`get_table`/`set_visibility` siguen igual.
- El `.xlsx` de salida no debe editarse a mano (queda de solo lectura).

## Fases

1. **Motor:** `Deserialize` en `Table`; `column_sort`/`column_order` del pivote.
2. **Backend de proyectos:** almacén, acumulación, export regenerado y solo
   lectura.
3. **Frontend:** pantalla de proyectos, "Añadir lote", orden de columnas.
4. **(Posterior)** perfil `bc_wqi` calculado completo (base + filtradas +
   `F1/F2/F3` + hojas derivadas; límites del Decreto 1076).
