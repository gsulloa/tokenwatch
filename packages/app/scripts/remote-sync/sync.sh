#!/usr/bin/env bash
# TokenWatch remote-sync: orquestador. Corre en el Mac.
#
# Lee <app-data>/hosts.conf (`<nombre> <alias-ssh>` por línea), ejecuta export.sh
# en cada host por SSH y deja los JSONL filtrados en
# <app-data>/sources/<nombre>/claude/. La app los ingiere sola.
#
# Códigos de salida: 0 todo bien (o nada que hacer); 1 hubo líneas inválidas o
# errores en algún host. Un host apagado (SSH 255) se omite y no es error.

set -euo pipefail
umask 077

staging=""

log() {
  printf '%s %s\n' "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$*"
}

cleanup() {
  if [ -n "$staging" ]; then
    rm -rf "$staging"
  fi
}

# Se invoca como `sync_host ... || failed=1`: dentro de la función `set -e` no
# aplica, así que cada comando que pueda fallar lleva `|| return 1`.
sync_host() {
  local name="$1" target="$2" data="$3" here="$4"
  local hostdir="$data/sources/$name"
  local since="" cursor_new work rc=0 count=0 file rel dest

  if [ -f "$hostdir/.cursor" ]; then
    since="$(head -n 1 "$hostdir/.cursor" 2>/dev/null || true)"
    if ! [[ "$since" =~ ^[0-9]{12}\.[0-9]{2}$ ]]; then
      since=""
    fi
  fi

  work="$(mktemp -d "$staging/host-XXXXXX")" || return 1

  ssh -T -o BatchMode=yes -o ConnectTimeout=20 -o ServerAliveInterval=15 \
    -o ServerAliveCountMax=4 -o ClearAllForwardings=yes -- "$target" \
    "bash -s -- $since" < "$here/export.sh" > "$work/export.tgz" || rc=$?

  if [ "$rc" -eq 255 ]; then
    log "$name: no disponible (apagado o SSH falló); se omite"
    return 0
  fi
  if [ "$rc" -ne 0 ]; then
    log "$name: el export falló con código $rc"
    return 1
  fi

  mkdir -p "$work/x" || return 1
  tar -xzf "$work/export.tgz" -C "$work/x" || { log "$name: archivo recibido inválido"; return 1; }

  cursor_new="$(head -n 1 "$work/x/cursor" 2>/dev/null || true)"
  if ! [[ "$cursor_new" =~ ^[0-9]{12}\.[0-9]{2}$ ]]; then
    log "$name: cursor recibido inválido"
    return 1
  fi

  if [ -d "$work/x/projects" ]; then
    while IFS= read -r -d '' file; do
      rel="${file#"$work/x/projects/"}"
      dest="$hostdir/claude/$rel"
      mkdir -p "$(dirname "$dest")" || return 1
      mv -f "$file" "$dest" || return 1
      count=$((count + 1))
    done < <(find "$work/x/projects" -type f -name '*.jsonl' -print0)
  fi

  mkdir -p "$hostdir" || return 1
  printf '%s\n' "$cursor_new" > "$hostdir/.cursor" || return 1
  log "$name: $count archivos actualizados"
  return 0
}

main() {
  local here data failed=0 name target extra
  here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
  data="${TOKENWATCH_DATA_DIR:-$HOME/Library/Application Support/com.tokenwatch.TokenWatch}"

  if [ ! -f "$data/hosts.conf" ]; then
    log "no hay hosts.conf; nada que sincronizar"
    exit 0
  fi

  mkdir -p "$data/sources"
  staging="$(mktemp -d "$data/sources/.staging-XXXXXX")"
  trap cleanup EXIT

  while read -r name target extra || [ -n "$name" ]; do
    case "$name" in
      "" | \#*) continue ;;
    esac
    if ! [[ "$name" =~ ^[A-Za-z0-9][A-Za-z0-9._-]*$ ]] || [ "$name" = "local" ] \
      || ! [[ "$target" =~ ^[A-Za-z0-9][A-Za-z0-9._@-]*$ ]] || [ -n "$extra" ]; then
      log "hosts.conf: línea inválida; se ignora"
      failed=1
      continue
    fi
    sync_host "$name" "$target" "$data" "$here" </dev/null || failed=1
  done < "$data/hosts.conf"

  if [ "$failed" -ne 0 ]; then
    exit 1
  fi
}

main "$@"
