#!/bin/sh
# Execute a test command against a disposable, loopback-only PostgreSQL server.
# No existing database/container is reused or removed. The exact image identity
# and test command exit status are recorded by the calling gate's log.
set -eu
if [ -n "${ALT_SERVER_TEST_POSTGRES_BIN:-}" ]; then
    exec "$(dirname "$0")/with-test-postgres-native.sh" "$@"
fi
[ "$#" -gt 0 ] || { echo 'usage: scripts/with-test-postgres.sh <command> [args...]' >&2; exit 2; }
image=${ALT_SERVER_TEST_POSTGRES_IMAGE:-postgres:18.6}
run=$(mktemp -d "${TMPDIR:-/tmp}/alt-postgres-test.XXXXXXXX")
container=''
cleanup() {
    if [ -n "$container" ]; then docker rm -f "$container" >/dev/null 2>&1 || true; fi
    rm -f "$run/env" "$run/container" "$run/port"
    rmdir "$run" 2>/dev/null || true
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
password=$(python3 -c 'import secrets; print(secrets.token_hex(32))')
umask 077
printf 'POSTGRES_PASSWORD=%s\n' "$password" > "$run/env"
docker image inspect "$image" --format 'PostgreSQL image: {{.Id}} {{json .RepoDigests}}'
# the table of locks is sized for tests that each make all the tables of a database
# at once, and the connections for the tests of every thread; there is no
# autovacuum, whose workers would hold back what a VACUUM of a test removes: all
# as in with-test-postgres-native.sh
. "$(dirname "$0")/test-postgres-threads.sh"
connections=$((threads * 12 + 20))
# a connection takes a few megabytes of its own beside what the server shares
memory=$((256 + connections * 4))m
container=$(docker run -d --rm --cpus 1 --memory "$memory" --env-file "$run/env" -p 127.0.0.1::5432 "$image" -c max_locks_per_transaction=512 -c max_connections=$connections -c autovacuum=off)
printf '%s\n' "$container" > "$run/container"
attempt=0
until docker exec "$container" pg_isready -U postgres >/dev/null 2>&1; do
    attempt=$((attempt + 1))
    if [ "$attempt" -ge 60 ]; then echo 'isolated PostgreSQL did not become ready' >&2; exit 1; fi
    sleep 1
done
docker port "$container" 5432/tcp > "$run/port"
port=$(python3 -c 'import pathlib,sys; print(pathlib.Path(sys.argv[1]).read_text().strip().rsplit(":",1)[1])' "$run/port")
# connect_timeout as in with-test-postgres-native.sh
ALT_SERVER_TEST_ADMIN_DSN="host=127.0.0.1 port=$port user=postgres dbname=postgres password=$password connect_timeout=60"
ALT_SERVER_TEST_ISOLATED=1
export ALT_SERVER_TEST_ADMIN_DSN ALT_SERVER_TEST_ISOLATED
"$@"
