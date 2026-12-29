#!/bin/sh
# Dumps the nonah database and proves the dump is readable by restoring it into
# a scratch database. Never writes to nonah, to nonah_test, or to the Homebrew
# cluster on 5432. Prints no credentials.
set -eu

PG_BIN="/opt/homebrew/opt/postgresql@16/bin"
ROOT="${NONAH_PG_ROOT:-$HOME/.local/share/nonah}"
BACKUP_DIR="${NONAH_BACKUP_DIR:-$ROOT/backups}"
KEEP="${NONAH_BACKUP_KEEP:-14}"
PORT=5433
SUPERUSER="nonah"
SOURCE_DB="nonah"
CHECK_DB="nonah_restore_check"

for tool in pg_dump pg_restore psql pg_isready; do
  if [ ! -x "$PG_BIN/$tool" ]; then
    echo "postgresql@16 $tool not found at $PG_BIN" >&2
    exit 1
  fi
done

if [ ! -f "$ROOT/cluster.pw" ]; then
  echo "cluster password file missing at $ROOT/cluster.pw; run scripts/postgres-dev.sh first" >&2
  exit 1
fi

if ! "$PG_BIN/pg_isready" -h 127.0.0.1 -p "$PORT" >/dev/null 2>&1; then
  echo "no cluster answering on 127.0.0.1:$PORT; run scripts/postgres-dev.sh first" >&2
  exit 1
fi

umask 077
mkdir -p "$BACKUP_DIR"
chmod 700 "$BACKUP_DIR"

STAMP="$(date +%Y%m%d-%H%M%S)"
DUMP="$BACKUP_DIR/$SOURCE_DB-$STAMP.dump"

export PGPASSWORD
PGPASSWORD="$(cat "$ROOT/cluster.pw")"

PSQL="$PG_BIN/psql -v ON_ERROR_STOP=1 -X -q --set=client_min_messages=warning -h 127.0.0.1 -p $PORT -U $SUPERUSER"

# The scratch database is dropped on every exit, success or failure, so a failed
# restore never leaves a half-written copy behind.
cleanup() {
  $PSQL -d postgres -c "DROP DATABASE IF EXISTS $CHECK_DB" >/dev/null 2>&1 || true
  unset PGPASSWORD
}
trap cleanup EXIT

"$PG_BIN/pg_dump" --format=custom --no-owner --no-privileges \
  -h 127.0.0.1 -p "$PORT" -U "$SUPERUSER" -d "$SOURCE_DB" -f "$DUMP"
chmod 600 "$DUMP"

$PSQL -d postgres -c "DROP DATABASE IF EXISTS $CHECK_DB" >/dev/null
$PSQL -d postgres -c "CREATE DATABASE $CHECK_DB" >/dev/null

"$PG_BIN/pg_restore" --no-owner --no-privileges --exit-on-error \
  -h 127.0.0.1 -p "$PORT" -U "$SUPERUSER" -d "$CHECK_DB" "$DUMP" >/dev/null

# A restore that creates empty tables is not a backup. Every table that holds
# the business must come back with the same number of rows.
TABLES="companies branches users company_memberships user_branches products branch_prices bills bill_lines audit_events"
FAILED=0
for table in $TABLES; do
  source_rows="$($PSQL -tA -d "$SOURCE_DB" -c "SELECT count(*) FROM $table")"
  restored_rows="$($PSQL -tA -d "$CHECK_DB" -c "SELECT count(*) FROM $table")"
  if [ "$source_rows" != "$restored_rows" ]; then
    echo "restore mismatch on $table: source $source_rows, restored $restored_rows" >&2
    FAILED=1
  else
    echo "  $table: $source_rows rows restored"
  fi
done

if [ "$FAILED" -ne 0 ]; then
  echo "backup FAILED the restore check: $DUMP" >&2
  exit 1
fi

# Keep only the newest dumps this script wrote; nothing else in the directory is
# touched.
if [ "$KEEP" -gt 0 ]; then
  ls -1t "$BACKUP_DIR/$SOURCE_DB-"*.dump 2>/dev/null | tail -n +"$((KEEP + 1))" | while read -r old; do
    rm -f "$old"
  done
fi

SIZE="$(wc -c < "$DUMP" | tr -d ' ')"
echo "backup verified: $DUMP ($SIZE bytes), restore check passed on $CHECK_DB"
