# Sourced by gate.sh: the directory under TMPDIR the tests of one run use.
#
# The tests make what they bring in a directory of this run under TMPDIR,
# removed when the run ends, interrupted or not, after what was left in it
# is named. One a run killed outright left is removed by the next run that
# finds its process gone, or that has its number.
own_tmp() {
    tmp_root=${TMPDIR:-/tmp}
    for left in "$tmp_root"/alt-gate.*; do
        case "${left##*.}" in ''|*[!0-9]*) continue ;; esac
        [ -d "$left" ] || continue
        # one another user left is not this run's to remove
        { [ "${left##*.}" != "$$" ] && ps -p "${left##*.}" >/dev/null 2>&1; } ||
            rm -rf "${left:?}" || :
    done
    run_tmp=$tmp_root/alt-gate.$$
    mkdir "$run_tmp"
    trap ended EXIT
    trap 'exit 129' HUP
    trap 'exit 130' INT
    trap 'exit 143' TERM
    TMPDIR=$run_tmp
    export TMPDIR
}
ended() {
    left=$(ls -A "$run_tmp")
    [ -z "$left" ] || echo "gate.sh: left in TMPDIR by the tests:" $left >&2
    rm -rf "${run_tmp:?}"
}
