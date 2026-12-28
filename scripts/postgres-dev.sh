#!/bin/sh
# Starts the project-owned Postgres cluster. Does not touch the Homebrew cluster on 5432.
set -eu

PG_BIN="/opt/homebrew/opt/postgresql@16/bin"
ROOT="${NONAH_PG_ROOT:-$HOME/.local/share/nonah}"
DATA="$ROOT/postgres"
SOCKET="$ROOT/run"
LOG="$ROOT/postgres.log"
PORT=5433
SUPERUSER="nonah"
APP_ROLE="nonah_app"
ENV_FILE="$(CDPATH= cd -- "$(dirname "$0")/.." && pwd)/.env"

if [ ! -x "$PG_BIN/initdb" ]; then
  echo "postgresql@16 binaries not found at $PG_BIN" >&2
  exit 1
fi

mkdir -p "$ROOT" "$SOCKET"
chmod 700 "$ROOT"

if [ ! -f "$DATA/PG_VERSION" ]; then
  umask 077
  openssl rand -hex 24 > "$ROOT/cluster.pw"
  openssl rand -hex 24 > "$ROOT/app.pw"
  chmod 600 "$ROOT/cluster.pw" "$ROOT/app.pw"
  "$PG_BIN/initdb" \
    -D "$DATA" \
    --username="$SUPERUSER" \
    --pwfile="$ROOT/cluster.pw" \
    --auth=scram-sha-256 \
    --encoding=UTF8 \
    --locale=en_US.UTF-8 \
    >/dev/null
  cat >> "$DATA/postgresql.conf" <<EOF
port = $PORT
listen_addresses = '127.0.0.1'
unix_socket_directories = '$SOCKET'
EOF
fi

if ! "$PG_BIN/pg_isready" -h 127.0.0.1 -p "$PORT" >/dev/null 2>&1; then
  "$PG_BIN/pg_ctl" -D "$DATA" -l "$LOG" start >/dev/null
  for _ in 1 2 3 4 5 6 7 8 9 10; do
    if "$PG_BIN/pg_isready" -h 127.0.0.1 -p "$PORT" >/dev/null 2>&1; then
      break
    fi
    sleep 0.2
  done
fi

"$PG_BIN/pg_isready" -h 127.0.0.1 -p "$PORT" >/dev/null

export PGPASSWORD
PGPASSWORD="$(cat "$ROOT/cluster.pw")"
PSQL="$PG_BIN/psql -v ON_ERROR_STOP=1 -h 127.0.0.1 -p $PORT -U $SUPERUSER -d postgres"

APP_PW="$(cat "$ROOT/app.pw")"
$PSQL <<SQL
DO \$\$
BEGIN
  IF NOT EXISTS (SELECT 1 FROM pg_roles WHERE rolname = '$APP_ROLE') THEN
    CREATE ROLE $APP_ROLE LOGIN PASSWORD '$APP_PW';
  END IF;
END
\$\$;
SELECT 'CREATE DATABASE nonah OWNER $APP_ROLE'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'nonah')\gexec
SELECT 'CREATE DATABASE nonah_test OWNER $APP_ROLE'
WHERE NOT EXISTS (SELECT 1 FROM pg_database WHERE datname = 'nonah_test')\gexec
SQL
unset PGPASSWORD

umask 077
cat > "$ENV_FILE" <<EOF
APP_ENV=local
APP_URL=http://127.0.0.1:8080
PORT=8080
DATABASE_URL=postgres://$APP_ROLE:$APP_PW@127.0.0.1:$PORT/nonah
TEST_DATABASE_URL=postgres://$APP_ROLE:$APP_PW@127.0.0.1:$PORT/nonah_test
SESSION_SECRET=$(openssl rand -hex 32)
BOOTSTRAP_ADMIN_USERNAME=admin
BOOTSTRAP_ADMIN_PASSWORD=$(openssl rand -hex 18)
EOF
chmod 600 "$ENV_FILE"

echo "cluster ready on 127.0.0.1:$PORT (databases nonah, nonah_test)"
