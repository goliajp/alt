#!/bin/sh
# Opt-in isolated local PostgreSQL runner for hosts without a Docker service.
# No existing cluster or TCP port is used. Requires explicitly selected tools.
set -eu
[ "$#" -gt 0 ] || { echo 'usage: with-test-postgres-native.sh <command> [args...]' >&2; exit 2; }
case "${ALT_SERVER_TEST_POSTGRES_BIN:-}" in /*) ;; *) echo 'ALT_SERVER_TEST_POSTGRES_BIN must name an absolute PostgreSQL bin directory' >&2; exit 2;; esac
bin=$ALT_SERVER_TEST_POSTGRES_BIN
for program in initdb pg_ctl postgres pg_dump pg_restore; do
    [ -x "$bin/$program" ] || { echo "missing PostgreSQL tool: $program" >&2; exit 2; }
done
run=$(mktemp -d "${TMPDIR:-/tmp}/alt-pg-native.XXXXXXXX")
owner=''
if [ "$(id -u)" -eq 0 ]; then
    command -v runuser >/dev/null 2>&1 || { echo 'root native runner requires runuser and nobody' >&2; exit 2; }
    owner=nobody
    chown "$owner" "$run"
fi
as_owner() {
    if [ -n "$owner" ]; then runuser -u "$owner" -- "$@"; else "$@"; fi
}
started=0
cleanup() {
    if [ "$started" -eq 1 ]; then
        as_owner "$bin/pg_ctl" -D "$run/data" -m immediate -w stop >/dev/null 2>&1 || true
    fi
    # Only the exact fresh directory allocated above belongs to this run.
    rm -rf "$run"
}
trap cleanup EXIT
trap 'exit 130' INT
trap 'exit 143' TERM
as_owner "$bin/initdb" -D "$run/data" -U alt_test --auth=trust --no-locale > "$run/initdb.log"
# This dedicated, mode-0700 socket directory is the only listener. PostgreSQL's
# TCP listener is disabled; the randomly allocated path isolates concurrent runs.
# Each test makes a database of its own, and a transaction that makes or drops the
# tables of one holds a lock for every table, index and sequence of it. With the
# tests of sixteen threads doing so at once the table of locks PostgreSQL sizes
# for its connections by default is filled, and whichever statement asks for the
# next lock fails with "out of shared memory".
# The tests of every thread run at once, each with a database and a server of
# its own: the test, the server's hold on its database, its pool and its
# background work have up to seven connections at once between them. A
# connection past the limit fails whichever test opens it, so there are twelve
# for each thread.
# There is no autovacuum. A worker that comes by the database of a test takes
# snapshots there, and a snapshot reaches back to the oldest transaction still
# running in any database of the server: another test dropping its database
# has one for as long as it waits for a checkpoint. A VACUUM in the database
# the worker is in removes nothing newer than that, and the tests that hold a
# table to its size after a VACUUM, or count the backends of their database,
# then fail for what another test did.
. "$(dirname "$0")/test-postgres-threads.sh"
connections=$((threads * 12 + 20))
as_owner "$bin/pg_ctl" -D "$run/data" -l "$run/server.log" -o "-h '' -k $run -c max_connections=$connections -c max_locks_per_transaction=512 -c autovacuum=off" -w start
started=1
"$bin/postgres" --version
# A server that is gone refuses the connection at once. The minute is for one
# that took the connection and answers nothing, stopped or stuck as it starts,
# which a test would wait for without end: it is no time a test is held to, and
# a loaded machine begins a session well within it.
ALT_SERVER_TEST_ADMIN_DSN="host=$run user=alt_test dbname=postgres connect_timeout=60"
ALT_SERVER_TEST_ISOLATED=1
PATH="$bin:$PATH"
export ALT_SERVER_TEST_ADMIN_DSN ALT_SERVER_TEST_ISOLATED PATH
"$@"
