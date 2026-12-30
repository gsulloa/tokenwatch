# Plan — #57 Consolidar uso de tokens de hosts remotos

Rama: `feat/57-remote-usage-sources` (desde `origin/dev`). Base de la PR: `dev`.

## 1. Contexto

**Qué pide la issue.** Sumar a TokenWatch el uso de Claude Code generado en uno o más
hosts remotos (misma cuenta), como origen separado del local. Fase 1: un script externo
trae por SSH solo campos de uso y la app ingiere esos archivos. Integrar el sync en la
app es fase 2 y queda fuera.

**Qué existe hoy** (verificado en el código).
- `packages/app/src-tauri/src/ingest/mod.rs`: `ingest(conn)` usa solo
  `claude_projects_dir()` y llama a `ingest_from(conn, base_dir, idx)`, que recorre
  `**/*.jsonl` y llama a `ingest_file`. El avance se guarda en `ingest_files` por ruta
  absoluta. Dedup: `message.id:requestId`.
- `derive_project_name(cwd, idx)` da `padre/repo`. Con `WorktreeIndex::empty()` **igual**
  lee del disco `<worktree>/.git` (`git_main_repo`); una ruta remota no debe hacerlo.
- `db/mod.rs`: esquema v8. `backfill_inner` re-deriva `project_name` de todas las filas.
  v2, v3, v4 y v8 lo usan, y corren antes de que exista la columna `source`.
- `budgets/mod.rs` (`compute_group_budgets`, paso 4) agrupa `SUM(cost)` por
  `project_name` y divide por el total de **todas** las filas, sin filtrar por origen.
- `usage/mod.rs`: el poll de 30 s y `refresh_usage` llaman a `ingest::ingest(&conn)` con
  el lock tomado.
- Specs: `usage-ingestion` y `project-budgets`. La issue las amplía, no las contradice.

**Decisiones.**
- **Etiqueta en `project_name`.** Las filas remotas se guardan como
  `"<proyecto> · <host>"` (espacio, U+00B7, espacio). Gráficos, tabla, "Hoy por
  proyecto" y el editor de grupos ya agrupan por `project_name`, así que los separan sin
  tocar SQL ni frontend. `project_path` conserva el `cwd` crudo.
- **Presupuestos sin cambio de lógica.** Al existir las filas remotas, el total ya las
  incluye: sin asignar van a "otros" y se pueden asignar a un grupo como cualquier
  proyecto. Se agrega un test que lo fija. Consecuencia que debe quedar documentada: el
  usuario asigna a mano cada `"<proyecto> · <host>"` a su grupo.
- **Sin mapeo de nombres.** Un worktree de Paseo remoto queda con su slug y uno de
  Conductor con `<repo>`. No se consultan índices ni archivos locales.
- **`source` = dónde** (`'local'` o el nombre del host). El proveedor es otro eje: los
  archivos viven en `sources/<host>/claude/`, para que Codex (#3) agregue
  `sources/<host>/codex/` y, si lo necesita, su propia columna. No se crea nada de eso ahora.
- **Índice incremental por host:** `ingest_files` ya se indexa por ruta absoluta y cada
  raíz es distinta. No hace falta tabla nueva.
- **App-data** (`directories::ProjectDirs`), en macOS:
  `~/Library/Application Support/com.tokenwatch.TokenWatch`. Contiene `hosts.conf` y
  `sources/`. La app no lee `hosts.conf` en fase 1.
- **Transporte:** una conexión SSH por host. El exporter va por stdin a `bash -s` y
  devuelve un `tar.gz` por stdout. No instala ni deja nada en el host (usa un `mktemp -d`
  que borra). Requisitos en el host: `bash`, `jq`, `tar`, `find`.
- **Incremental del pull:** cursor `YYYYMMDDhhmm.SS` en UTC, tomado del **reloj del
  host** al empezar. Sin cursor se exporta todo. Cada sesión modificada se reexporta
  completa y reemplaza a la anterior; la dedup evita duplicados.
- **Host apagado:** SSH sale con 255; se registra y se omite con éxito. El script no
  llama a AWS. La documentación debe advertir que el `ProxyCommand` del alias no puede
  encender la instancia.
- **Compatibilidad:** los scripts deben funcionar en bash 3.2 (`/bin/bash` de macOS):
  sin `mapfile`, `declare -A` ni `${x,,}`.
- **Línea final sin terminar:** `ingest_file` cuenta como leída una última línea a medio
  escribir y puede perder ese evento. El exporter evita el problema para los hosts
  (descarta JSON inválido, siempre termina en `\n`, reemplazo atómico). El bug local no se
  corrige aquí; ver "Seguimiento".

El diseño de los scripts se probó con un prototipo descartado: bash 3.2 y 5.2, `ssh`
falso, línea truncada, host caído y repetición sin cambios.

## 2. Archivos a tocar

- `packages/app/src-tauri/src/db/mod.rs` — modificar: `data_dir()`, migración v9, `source`
  en `UsageEventRow`/`insert_event`, backfill consciente del origen, tests.
- `packages/app/src-tauri/src/ingest/mod.rs` — modificar: orígenes, etiqueta de host,
  `ingest_all`, tests.
- `packages/app/src-tauri/src/budgets/mod.rs` — modificar: solo tests.
- `packages/app/src-tauri/src/usage/mod.rs` — modificar: solo literales de tests.
- `packages/app/scripts/remote-sync/export.sh` — crear: exporter que corre en el host.
- `packages/app/scripts/remote-sync/sync.sh` — crear: orquestador en el Mac.
- `packages/app/src-tauri/tests/remote_sync.rs` — crear: test de extremo a extremo.
- `docs/REMOTE_SYNC.md` — crear: instalación, configuración, launchd, desinstalación.
- `README.md` — modificar: un bullet en "Ingestion engine".
- `openspec/specs/usage-ingestion/spec.md` y `openspec/specs/project-budgets/spec.md` —
  modificar (sección 9).

Sin cambios en frontend, comandos Tauri, capabilities, CSP ni dependencias.

## 3. Pasos ordenados

### A. Base de datos (`db/mod.rs`)

1. Extraer de `open_default` `pub(crate) fn data_dir() -> Option<std::path::PathBuf>`
   (mismo `ProjectDirs::from("com", "tokenwatch", "TokenWatch")`, con `.map`).
   `open_default` la usa y conserva su `expect` actual.
2. Agregar `fn has_source_column(conn: &Connection) -> SqlResult<bool>`:
   `SELECT EXISTS(SELECT 1 FROM pragma_table_info('usage_events') WHERE name = 'source')`.
3. Agregar `apply_v9`: si `!has_source_column(conn)?`, ejecutar
   `ALTER TABLE usage_events ADD COLUMN source TEXT NOT NULL DEFAULT 'local';`.
   Sin índice y sin recalcular nada: las filas existentes quedan `'local'` por el default.
4. En `migrate`, bloque `if version < 9` con el patrón de v5 (transacción,
   `apply_v9(&tx)?`, `set_meta(&tx, "schema_version", "9")?`, commit).
5. Agregar `pub source: &'a str` al final de `UsageEventRow` y la columna `source` (`?15`)
   en `insert_event`. `ON CONFLICT(dedup_key) DO NOTHING` no cambia. Agregar
   `source: "local"` a todos los literales existentes (`db`, `budgets`, `usage`).
6. `backfill_inner`: si existe la columna, seleccionar también `source`; si no, usar
   `'local'` como literal en el SELECT (v2–v8 corren sobre bases sin ella). La clave de
   `cache` pasa a `(source, project_path)` y el nombre se calcula con
   `crate::ingest::derive_source_project_name(&source, Some(&project_path), idx)`.
   Actualizar el doc-comment.

### B. Ingesta (`ingest/mod.rs`)

7. Agregar `pub const LOCAL_SOURCE: &str = "local";`.
8. `WorktreeIndex`: campo `skip_git: bool` (default `false`; ponerlo también en `new`) y
   constructor `fn without_git() -> Self` (vacío con `skip_git: true`). `git_main_repo`
   devuelve `None` al inicio si `skip_git`.
9. Agregar
   `pub fn derive_source_project_name(source: &str, cwd: Option<&str>, idx: &WorktreeIndex) -> String`:
   - `source == LOCAL_SOURCE` → `derive_project_name(cwd, idx)`.
   - Si no → `format!("{} \u{00b7} {source}", derive_project_name(cwd, &WorktreeIndex::without_git()))`.
     Sin `cwd` queda `"unknown · <host>"`.
10. Renombrar el cuerpo de `ingest_from` a
    `fn ingest_source(conn, base_dir: &Path, source: &str, idx) -> anyhow::Result<IngestSummary>`.
    `ingest_from` conserva su firma pública y delega con `LOCAL_SOURCE`. `ingest_file`
    recibe `source`, usa `derive_source_project_name` y lo guarda en la fila.
11. Agregar `fn is_valid_source_name(name: &str) -> bool`: primer carácter ASCII
    alfanumérico, resto alfanumérico o `.`, `_`, `-`, y distinto de `local`.
12. Agregar `fn remote_sources(sources_dir: &Path) -> Vec<(String, PathBuf)>`: lista los
    subdirectorios reales (con `DirEntry::file_type`, sin seguir symlinks) de nombre
    válido que contengan `claude/`; devuelve `(host, <dir>/claude)` ordenado por host.
    Directorio inexistente → vector vacío sin log; otro error → `tracing::warn!` y vacío.
    `.staging-*` queda excluido por el nombre.
13. Agregar
    `pub fn ingest_all(conn: &Connection, local_base: Option<&Path>, sources_dir: Option<&Path>, idx: &WorktreeIndex) -> anyhow::Result<IngestSummary>`:
    ingiere primero el local (propaga su error con `?`, como hoy) y luego cada origen
    remoto (error → `tracing::warn!` y sigue). Suma los tres contadores.
14. `ingest(conn)` llama a `ingest_all` con `claude_projects_dir()`,
    `db::data_dir().map(|d| d.join("sources"))` y `WorktreeIndex::load_default()`.
    Conserva el `warn` si no hay home. Actualizar el doc del módulo.

### C. Scripts (`packages/app/scripts/remote-sync/`, ambos con `chmod +x`)

Ambos: `#!/usr/bin/env bash`, `set -euo pipefail`, `umask 077`, todo dentro de `main()` y
`main "$@"` como última línea (obligatorio en `export.sh`: bash lo lee por stdin).
Mensajes en español.

15. `export.sh [cursor]` — por stdout sale **solo** el tar; los errores van a stderr.
    1. `export COPYFILE_DISABLE=1`. Sin `jq` → exit 3. Sin `$HOME/.claude/projects` →
       exit 4, con el mensaje "no existe ~/.claude/projects; revisa el usuario del alias SSH".
    2. `tmp="$(mktemp -d)"` (variable global, para el trap) y `trap 'rm -rf "$tmp"' EXIT`.
       Crear `$tmp/out/projects`.
    3. **Antes** de buscar archivos: `date -u +%Y%m%d%H%M.%S > "$tmp/out/cursor"`.
    4. `TZ=UTC touch -t "${since:-197001020000.00}" "$tmp/since"` y
       `find "$root" -type f -name '*.jsonl' -newer "$tmp/since" -print0`, leído con
       `while IFS= read -r -d '' file`. No usar `-newermt` (no es portable).
    5. Por archivo, misma ruta relativa bajo `out/projects/`:
       `jq -cR "$FILTER" < "$file" > "$out"`. Si falla y el archivo todavía existe →
       exit 5; si ya no existe, borrar la salida y seguir. Borrar salidas vacías.
    6. `tar -C "$tmp/out" -czf - .`

    `FILTER` exacto (lista blanca; es la garantía de privacidad):

    ```jq
    def s: if type == "string" then . else null end;
    def n: if type == "number" and . >= 0 then floor else 0 end;
    fromjson?
    | select(type == "object" and .type == "assistant")
    | select((.message | type) == "object" and (.message.usage | type) == "object")
    | { type: "assistant", requestId: (.requestId | s), sessionId: (.sessionId | s),
        cwd: (.cwd | s), timestamp: (.timestamp | s), gitBranch: (.gitBranch | s),
        message: { id: (.message.id | s), model: (.message.model | s),
          usage: (.message.usage | {
            input_tokens: (.input_tokens | n), output_tokens: (.output_tokens | n),
            cache_creation_input_tokens: (.cache_creation_input_tokens | n),
            cache_read_input_tokens: (.cache_read_input_tokens | n) }) } }
    ```

16. `sync.sh`:
    1. `data="${TOKENWATCH_DATA_DIR:-$HOME/Library/Application Support/com.tokenwatch.TokenWatch}"`.
       `log()` escribe a stdout con timestamp UTC. Sin `$data/hosts.conf` → mensaje y exit 0.
    2. `mkdir -p "$data/sources"`; staging con `mktemp -d "$data/sources/.staging-XXXXXX"`
       (mismo volumen, para que `mv` sea atómico) y trap de limpieza.
    3. Leer `hosts.conf` con `while read -r name target extra || [ -n "$name" ]`; saltar
       vacías y `#`. Validar `name` con `^[A-Za-z0-9][A-Za-z0-9._-]*$` y distinto de
       `local`, `target` con `^[A-Za-z0-9][A-Za-z0-9._@-]*$` y `extra` vacío. Línea
       inválida → log, marcar fallo y seguir con la siguiente.
    4. Por host, `sync_host`. Se invoca como `sync_host … || failed=1`, lo que **desactiva
       `set -e` adentro**: cada comando que pueda fallar lleva `|| return 1`.
       - Leer `sources/<host>/.cursor`; si no cumple `^[0-9]{12}\.[0-9]{2}$`, tratarlo como vacío.
       - `ssh -T -o BatchMode=yes -o ConnectTimeout=20 -o ServerAliveInterval=15 -o ServerAliveCountMax=4 -o ClearAllForwardings=yes -- "$target" "bash -s -- $since" < "$here/export.sh" > "$work/export.tgz"`
       - rc 255 → log "no disponible (apagado o SSH falló); se omite", `return 0`, sin
         tocar datos ni cursor. Otro rc distinto de 0 → log con el código y `return 1`.
       - Extraer en un directorio nuevo dentro del staging y validar el `cursor` recibido
         con la misma regex.
       - Mover solo archivos regulares `*.jsonl` de `projects/` a
         `sources/<host>/claude/<ruta relativa>` con `mkdir -p` + `mv -f`. Nunca borrar
         archivos ya sincronizados.
       - **Al final**, escribir `.cursor`. Log `"<host>: N archivos actualizados"`; nunca
         rutas ni proyectos.
    5. Exit 1 si algo falló; 0 si no. Un host con error no impide sincronizar los demás.

### D. Documentación

17. `docs/REMOTE_SYNC.md` en español, solo con valores inventados (`remote-host-1`):
    - Qué hace, qué campos copia y que nunca copia mensajes. Requisitos en el host.
    - Alias SSH ya configurado, para el mismo usuario que corre Claude Code. Probar
      primero `ssh -o BatchMode=yes remote-host-1 true`. Advertencia: el `ProxyCommand`
      no debe encender la instancia.
    - Instalar copiando los dos scripts juntos a `~/.local/share/tokenwatch/remote-sync/`.
    - `hosts.conf`: `<nombre> <alias-ssh>` por línea. El nombre es la etiqueta visible;
      cambiarlo después crea un origen nuevo y **no** renombra el historial (la dedup
      conserva las filas con el nombre anterior).
    - Ejecución manual y plist de LaunchAgent `com.tokenwatch.remote-sync`: `StartInterval`
      900, `RunAtLoad`, `ProcessType` `Background`, rutas absolutas con el marcador
      `/Users/TU_USUARIO`, logs en `~/Library/Logs/tokenwatch-remote-sync.log`, y
      `EnvironmentVariables.PATH` `/opt/homebrew/bin:/usr/local/bin:/usr/bin:/bin` (launchd
      no hereda el PATH que necesita el `ProxyCommand`). Comandos `launchctl bootstrap` y
      `launchctl bootout`.
    - Problemas: códigos 3, 4 y 5; "no disponible" también aparece con credenciales
      vencidas o llave sin agente. Para volver a
      copiar todos los archivos, borrar `sources/<host>/.cursor`.
    - Asignar los proyectos `"<proyecto> · <host>"` a sus grupos de presupuesto.
18. `README.md`, en "Ingestion engine" (inglés): `Optionally includes usage from remote
    hosts over SSH, shown as separate projects (see docs/REMOTE_SYNC.md).` con enlace.
19. Actualizar las specs (sección 9).

## 4. Tests

Todos con `tempfile` y datos inventados. Los tests existentes de versión que afirman `"8"`
(`test_schema_creation` y `test_v5_tables_exist_after_migration`) pasan a `"9"`.

`db/mod.rs`:
- `test_v9_adds_source_to_existing_rows`: con una base en archivo temporal con
  `apply_v1` + `apply_v5`, `schema_version = "8"` y una fila insertada por SQL sin
  `source`, `open_at` deja `source = 'local'`, el resto igual y versión `"9"`.
- `test_v9_idempotent`: `apply_v9` dos veces no da error.
- `test_v1_db_migrates_to_v9`: una base v1 con una fila **cuyo `project_path` no sea de
  Paseo ni Conductor** migra sin error (el backfill corre sin la columna). Como v8 llama a
  `load_default()` si hay filas y leería el home real, probarlo llamando a `apply_v1`,
  `apply_v2` y `apply_v9` directamente, no con `migrate`.
- `test_backfill_keeps_remote_label`: una fila local y una remota con el **mismo**
  `project_path` de Conductor; tras el backfill con `v8_idx()` la local queda
  `inventures/tub2` y la remota `tub2 · remote-host-1`.

`ingest/mod.rs`:
- `test_derive_source_project_name`: `/home/dev/demo` → `dev/demo` en local y
  `dev/demo · remote-host-1` en remoto; sin cwd → `unknown · remote-host-1`.
- `test_derive_remote_ignores_local_git_file`: con `make_git_worktree` (archivo `.git`
  válido), el origen remoto da `<slug> · remote-host-1`.
- `test_is_valid_source_name`: acepta `remote-host-1`; rechaza `local`, `.staging-x`, vacío y `a b`.
- `test_ingest_all_local_and_two_hosts`: local + dos hosts con ids distintos → 3 filas,
  `source` y nombres correctos, suma de tokens exacta; la segunda corrida inserta 0 y
  omite 3 archivos.
- `test_ingest_all_same_event_in_two_sources_counts_once`: el mismo id en local y en un
  host → una fila, `source = 'local'`.
- `test_ingest_all_without_sources_dir`: directorio inexistente → mismo resultado que `ingest_from`.

`budgets/mod.rs`:
- `test_remote_usage_counts_in_group_shares`: sesión activa al 42 %; `demo` cuesta 1.0 en
  un grupo y `demo · remote-host-1` cuesta 3.0 sin asignar → grupo 25 % y "otros" 75 %.
  Al asignar el remoto al mismo grupo → 100 % y `session_weighted_pct` 42.

`tests/remote_sync.rs` (`#![cfg(unix)]`; ejecuta los scripts reales desde
`CARGO_MANIFEST_DIR/../scripts/remote-sync`). Un `ssh` falso en un directorio antepuesto a
`PATH` descarta opciones, sale con 255 si no existe `$FAKE_HOSTS/<alias>` y, si existe,
ejecuta el comando con `HOME="$FAKE_HOSTS/<alias>" exec bash -c "$2"`. Requiere `jq`
(incluido en los runners `ubuntu-latest` y en macOS reciente); si falta, el test debe
fallar con un mensaje claro, no omitirse.
- `sync_two_hosts_and_ingest_without_duplicates`: dos hosts; sync + `ingest_all` en una DB
  temporal; totales por origen exactos. Repetir sync e ingesta → mismas filas. Agregar un
  evento en un host → exactamente una fila más.
- `sync_never_copies_message_content`: el host tiene líneas `user` y `assistant` con
  `SECRET_CONTENT` en `content` y en un campo desconocido; el marcador no aparece en
  ningún archivo bajo `sources/`.
- `sync_drops_partial_line_until_complete`: última línea truncada → no se exporta; al
  completarla, el siguiente sync e ingesta la agregan una sola vez.
- `sync_skips_unreachable_host`: un alias inexistente y uno válido → exit 0, el válido se
  sincroniza y el otro no crea datos.
- `sync_rejects_invalid_config_lines`: `local remote-a` y `bad -oProxyCommand=x` → exit 1,
  sin directorios para ellos; una línea válida del mismo archivo sí se sincroniza.

## 5. Criterios de aceptación

- `[auto]` Dos hosts y el local suman bien y sin duplicados al repetir:
  `cargo test --test remote_sync` y `cargo test test_ingest_all`.
- `[auto]` Ningún contenido de mensajes sale del host:
  `cargo test --test remote_sync sync_never_copies_message_content`.
- `[auto]` Sin hosts, la ingesta local no cambia:
  `cargo test test_ingest_all_without_sources_dir` y los tests previos de `ingest`.
- `[auto]` Migración v9: `cargo test v9`.
- `[auto]` El backfill conserva la etiqueta remota: `cargo test test_backfill_keeps_remote_label`.
- `[auto]` Los grupos incluyen el uso remoto: `cargo test test_remote_usage_counts_in_group_shares`.
- `[auto]` Un host caído no es error ni bloquea a los demás:
  `cargo test --test remote_sync sync_skips_unreachable_host`.
- `[auto]` Sintaxis válida en bash 3.2 (macOS):
  `/bin/bash -n packages/app/scripts/remote-sync/sync.sh`, y lo mismo con `export.sh`.
- `[auto]` `pnpm check` en verde.
- `[escritorio]` Flujo real, con el host **ya encendido**:
  1. Respaldar `tokenwatch.db` con la app cerrada (v9 no tiene migración inversa).
  2. Seguir `docs/REMOTE_SYNC.md`: crear `hosts.conf` y correr `sync.sh`. Debe registrar N
     archivos y salir con 0.
  3. Abrir la app con `pnpm tauri:dev`. En 30 s, el dashboard por proyecto muestra
     entradas `"<proyecto> · <host>"` separadas de las locales.
  4. Repetir `sync.sh`: los totales de un rango ya cerrado no cambian.
  5. Asignar un proyecto remoto a un grupo: su porcentaje sube.
- `[escritorio]` Con el host apagado, correr `sync.sh`: registra "no disponible", sale con
  0 y la instancia sigue apagada.
- `[escritorio]` Cargar el LaunchAgent y confirmar en su log una ejecución al cargar y otra
  a los 15 minutos.

## 6. Privacidad y secretos

- **Lee:** en el host, `~/.claude/projects/**/*.jsonl`; en el Mac, `hosts.conf`.
- **Sale del host:** solo la lista blanca del filtro, más las rutas relativas de los
  archivos (que codifican el `cwd`, ya incluido). Va por SSH directo al Mac.
- **Persiste:** los JSONL filtrados en `sources/<host>/claude/` con permisos `077`, y en
  SQLite los mismos campos que hoy más `source`.
- **IPC y red de la app:** sin comandos, endpoints, CSP ni capabilities nuevos. La app no
  ejecuta SSH. El frontend recibe el nombre del host dentro del nombre de proyecto.
- **Logs:** nombre del host, conteos y códigos de salida. El stderr de `ssh` puede incluir
  identificadores del `ProxyCommand`: queda en el log local y no debe pegarse en issues.
- El script no contiene ni pide credenciales; las usa el alias SSH del usuario.
- Entradas no confiables: alias y cursor se validan antes de usarse, y del tar solo se
  mueven archivos regulares `*.jsonl`.
- **Repo público:** nada de rutas, hosts, instancias ni cuentas reales en scripts, tests,
  docs, commits o PR.

## 7. Rendimiento y batería

- El pull corre en otro proceso: no toma el lock de la DB ni participa del poll de 30 s.
- Con hosts, el poll agrega un listado de `sources/` y un `stat` por archivo remoto. Sin
  hosts, un solo `read_dir` fallido. Los archivos sin cambios no se releen.
- La primera ingesta del historial remoto ocurre bajo el lock, igual que la primera
  ingesta local hoy: puede demorar la UI una vez.
- `ALTER TABLE ADD COLUMN` con default no reescribe filas. Sin consultas ni re-renders nuevos.
- launchd cada 15 min hace una conexión por host; después de la primera, solo viajan las
  sesiones modificadas.

## 8. Correctitud de datos

- **Tokens y costo:** los mismos cuatro contadores y `pricing::cost`, calculado en el Mac.
- **Dedup:** clave global sin cambios. Si un evento está en dos orígenes se cuenta una vez y
  gana el primero ingerido (en una misma corrida, el local).
- **Offset de líneas:** el filtro es determinista y conserva el orden, así que la
  reexportación de un log que solo crece también solo crece. **Si algún día `FILTER` cambia qué
  líneas emite, los offsets guardados en `ingest_files` dejan de valer** y borrar `.cursor`
  no basta: habría que reiniciar esos offsets. Dejarlo como comentario en `export.sh`.
- **Cursor:** se escribe al final; una interrupción solo provoca reexportar. Se toma antes
  de buscar, así un archivo modificado durante el export vuelve a salir.
- **Tiempo:** timestamps UTC del log; el agrupado por día local no cambia. El cursor usa el
  reloj del host, así que un desfase con el Mac no pierde datos.
- **Cobertura:** lo que Claude Code borró del host antes del primer sync no se recupera. El
  uso hecho entre el último sync y el apagado aparece al volver a encenderlo.
- **Migración v9:** idempotente por `has_source_column`; el backfill es el default `'local'`.

## 9. Spec de openspec

`openspec/specs/usage-ingestion/spec.md`:

1. En "Backfill de nombres de proyecto existentes", agregar al final del párrafo: "El
   backfill MUST derivar el nombre según el `source` de cada fila, conservando la etiqueta
   de host de las filas remotas." En "Versión de esquema tras la migración", cambiar `8` por `9`.
2. Agregar al final:

```markdown
### Requirement: Orígenes de uso remotos
El sistema SHALL ingerir, además del origen local, cada directorio `<app-data>/sources/<host>/claude/**/*.jsonl` con el mismo parser y avance incremental por archivo. Cada evento MUST guardar su origen en `source` (`local` o el nombre del host). La clave de deduplicación MUST NOT depender del origen. El `project_name` de un evento remoto MUST ser `"<proyecto> · <host>"`, derivado solo de su `cwd`, sin consultar índices ni archivos locales. La ausencia de `sources/` MUST NOT afectar la ingesta local.

#### Scenario: Local y hosts remotos
- **WHEN** hay eventos distintos en el origen local y en dos hosts
- **THEN** cada uno se cuenta una vez, con su `source`, y los remotos aparecen como proyectos separados con la etiqueta de su host

#### Scenario: Evento repetido entre orígenes
- **WHEN** el mismo `message.id` + `requestId` aparece en dos orígenes
- **THEN** existe una sola fila

#### Scenario: Sin hosts configurados
- **WHEN** no existe `<app-data>/sources`
- **THEN** la ingesta local funciona igual y no se registra ningún error

### Requirement: Sincronización externa de hosts remotos
El script de sincronización SHALL traer por SSH, desde cada host de `<app-data>/hosts.conf`, solo campos de uso (tipo, ids, modelo, cuatro conteos de token, timestamp, `cwd`, rama y sesión). MUST NOT transferir contenido de mensajes, MUST descartar líneas incompletas o inválidas y MUST NOT encender hosts. La primera sincronización SHALL importar todo el historial disponible. MUST ejecutarse fuera del proceso de la app.

#### Scenario: Host no disponible
- **WHEN** un host configurado no responde por SSH
- **THEN** se omite sin error, sus datos previos se conservan y los demás hosts se sincronizan

#### Scenario: Contenido de mensajes
- **WHEN** un log del host contiene texto de mensajes
- **THEN** ese texto no aparece en los archivos sincronizados ni en la base de datos

#### Scenario: Sincronización repetida
- **WHEN** se sincroniza e ingiere dos veces sin uso nuevo
- **THEN** no se crean filas adicionales
```

`openspec/specs/project-budgets/spec.md`, en "Participación de costo local y estimado de
sesión ponderado por grupo", agregar tras el primer párrafo: "El costo de la ventana MUST
incluir los eventos de todos los orígenes, locales y remotos." Y el escenario:

```markdown
#### Scenario: Uso remoto en las proporciones
- **WHEN** en la ventana un grupo tiene $1 local y un proyecto remoto sin grupo tiene $3
- **THEN** `local_cost_share_pct` es 25 % para el grupo y 75 % para "otros"
```

## 10. Título de PR propuesto

`feat(ingest): include Claude usage from remote hosts as separate projects`

## Fuera de alcance / seguimiento

- **Fase 2 (sync dentro de la app).** Queda preparado: `hosts.conf` en app-data, `sync.sh`
  invocable como subproceso, y códigos de salida definidos. Deberá correr sin el lock de
  `conn` y con su propio intervalo.
- **Bug local de la última línea sin terminar** en `ingest_file`: abrir una issue `fix`
  aparte. Propuesta: no contar la última línea si no termina en `\n` y no es JSON válido.
- Codex (#3), agentes remotos en el panel, filtro por origen en la UI, nombre de repo
  principal para worktrees remotos y renombrado de hosts con historial.
- El popover dice "costo local" para una cifra que ahora puede incluir hosts remotos
  (sigue siendo costo calculado localmente). No se cambia el copy en esta issue.
