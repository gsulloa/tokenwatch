#!/usr/bin/env bash
# TokenWatch remote-sync: exporter. Corre EN EL HOST REMOTO (lo envía sync.sh por
# stdin a `bash -s -- [cursor]`; no se instala nada en el host).
#
# Escribe por stdout SOLO un tar.gz con los campos de uso de las sesiones de
# Claude Code modificadas desde `cursor` (YYYYMMDDhhmm.SS, UTC, reloj del host).
# Los errores van a stderr. Códigos de salida: 3 sin jq, 4 sin
# ~/.claude/projects, 5 falló el filtro de un archivo.
#
# Requisitos en el host: bash, jq, tar, find.
#
# IMPORTANTE (offsets): el filtro es determinista y conserva el orden, por lo que
# reexportar un log que solo crece también solo crece. Si alguna vez FILTER cambia
# qué líneas emite, los offsets guardados en `ingest_files` (app) dejan de valer y
# borrar `.cursor` no basta: habría que reiniciar esos offsets.

set -euo pipefail
umask 077

# Lista blanca de campos: es la garantía de privacidad. Nunca copia contenido.
FILTER='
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
'

tmp=""

main() {
  local since="${1:-}"
  local root="$HOME/.claude/projects"
  local file rel out

  export COPYFILE_DISABLE=1

  if ! command -v jq >/dev/null 2>&1; then
    echo "falta jq en el host" >&2
    exit 3
  fi
  if [ ! -d "$root" ]; then
    echo "no existe ~/.claude/projects; revisa el usuario del alias SSH" >&2
    exit 4
  fi

  tmp="$(mktemp -d)"
  trap 'rm -rf "$tmp"' EXIT
  mkdir -p "$tmp/out/projects"

  # Cursor tomado ANTES de buscar archivos: lo modificado durante el export
  # vuelve a salir en la siguiente corrida.
  date -u +%Y%m%d%H%M.%S > "$tmp/out/cursor"

  TZ=UTC touch -t "${since:-197001020000.00}" "$tmp/since"

  while IFS= read -r -d '' file; do
    rel="${file#"$root"/}"
    out="$tmp/out/projects/$rel"
    mkdir -p "$(dirname "$out")"
    if ! jq -cR "$FILTER" < "$file" > "$out" 2>/dev/null; then
      if [ -e "$file" ]; then
        echo "falló el filtro de uso en un archivo de sesión" >&2
        exit 5
      fi
      rm -f "$out"
      continue
    fi
    if [ ! -s "$out" ]; then
      rm -f "$out"
    fi
  done < <(find "$root" -type f -name '*.jsonl' -newer "$tmp/since" -print0)

  tar -C "$tmp/out" -czf - .
}

main "$@"
