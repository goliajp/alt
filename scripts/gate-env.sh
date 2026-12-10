# Sourced by gate.sh: what the tests run in.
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

# The tests bind local sockets in repositories they make, up to this many
# bytes below the directory of the run, at names the address of a local
# socket is to have room for: a daemon whose repository lies deeper binds
# its socket elsewhere, which those tests do not look for.
below=48
tmp_has_room() {
    case "$(uname -s)" in Darwin) room=104 ;; *) room=108 ;; esac
    written=$(cd "$TMPDIR" && pwd -P)
    [ $((${#written} + below)) -lt "$room" ] ||
        die "$class: TMPDIR is too long for the tests: they bind local sockets up to $below bytes below $written, which is ${#written} bytes, and a local socket has room for $((room - 1)) here; name a TMPDIR whose directory of the run, written out with links resolved, is at most $((room - below - 1)) bytes"
}

# The tests set what alt says beside what git says, as git 2.56 says it.
git_new_enough() {
    said=$(git --version) || die "$class: the tests compare alt with git, and there is no git to run"
    version=${said#git version }
    version=${version%% *}
    major=${version%%.*}
    minor=${version#*.}
    minor=${minor%%.*}
    { [ "$major" -gt 2 ] || { [ "$major" -eq 2 ] && [ "$minor" -ge 56 ]; }; } 2>/dev/null ||
        die "$class: the tests compare alt with git 2.56 or later, and the git on PATH ($(command -v git)) is $version: put one first on PATH"
}
