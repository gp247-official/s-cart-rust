#!/bin/sh
# Checks what `site-common.sh` decides when an update fails, is interrupted or is taken back. No site is needed: the steps
# of `docker/site.sh` and `systemd/site.sh` are replaced by small functions that write down what was done.
#
#   sh deploy/tests/order-of-steps.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
# Only the temporary folder made above.
trap 'rm -rf "${work:?}"' EXIT
failures=0

# The trial site: `web` and `next` name the version each web server runs, `visitors` where visitors are sent, and
# `background` the version of the queue worker. A version listed in `broken` does not open its home page.
new_site() {
    rm -rf "${work:?}/site"
    mkdir -p "$work/site/state"
    cd "$work/site"
    echo 1 > web
    echo 1 > background
    echo web > visitors
    : > broken
    : > next
    : > plan
}

# Runs the script as a process of its own: site <command> [options]. `$gives` is the version to install.
site() {
    # shellcheck disable=SC2016
    code=0
    gives=${gives:-2} die_at=${die_at:-} sh -c '
        state=$PWD/state
        . "$0/../site-common.sh"
        SETTLE=0
        dies() { [ "$die_at" != "$1" ] || exit 9; }
        works() { [ -s "$1" ] && ! grep -qx "$(cat "$1")" broken; }
        can_move_visitors() { :; }
        web_is_healthy() { works web; }
        next_is_healthy() { works next; }
        start_next() { [ -s next ] || cp given next; }
        next_log() { :; }
        remove_next() { : > next; }
        get_new_version() {
            echo "$gives" > given
            [ "$gives" != "$(cat web)" ] || runs_already "Version $gives"
        }
        has_previous() { [ -s previous ]; }
        take_previous_version() { cp previous given; }
        keep_running_version() { remember old "$(cat web)"; }
        running_version() { cat web; }
        back_up() { echo "made" >> backups; made_backup=backup-$(wc -l < backups | tr -d " "); }
        new_version() {
            case "$*" in
                *--check*) printf "{\"pending_count\":%s,\"breaking_count\":%s}\n" "$(wc -l < plan | tr -d " ")" "$(grep -c breaking plan || true)" ;;
                *)
                    # The tables change first; a later step of the update can still fail.
                    : > plan
                    [ "$die_at" != data ]
                    ;;
            esac
        }
        visitors_to_next() { echo next > visitors; dies moved; }
        visitors_to_web() { echo web > visitors; }
        replace_web() { cp web previous; cp given web; dies replaced; }
        put_old_web_back() { recall old > web; }
        replace_background() { cp web background; dies background; }
        tell_what_is_left() { :; }
        status() { :; }
        usage() { :; }
        take_option() { fail "unknown option"; }
        main "$@"
    ' "$here" "$@" > output 2>&1 || code=$?
    die_at=
}

# expect <what> <exit code> <web> <visitors> [text of the answer]
expect() {
    if [ "$code" != "$2" ] || [ "$(cat web)" != "$3" ] || [ "$(cat visitors)" != "$4" ] || ! grep -q -- "${5:-}" output; then
        failures=$((failures + 1))
        printf 'FAILED: %s\n  exit %s, web %s, visitors %s\n' "$1" "$code" "$(cat web)" "$(cat visitors)"
        sed 's/^/  | /' output
    else
        printf 'ok: %s\n' "$1"
    fi
}

# note <what> <expected> <found>
note() {
    if [ "$2" = "$3" ]; then
        printf 'ok: %s\n' "$1"
    else
        failures=$((failures + 1))
        printf 'FAILED: %s\n  expected %s, found %s\n' "$1" "$2" "$3"
    fi
}

new_site
site upgrade
expect "an update" 0 2 web "Done: 2"
site rollback
expect "back to the version before" 0 1 web "Done: 1"
site rollback
expect "one step back only" 1 1 web "undone already"

new_site
echo 2 > broken
site upgrade
expect "a new version that does not start leaves the site alone" 1 1 web "did not notice"

for moment in moved replaced background; do
    new_site
    die_at=$moment
    site upgrade
    site upgrade
    expect "interrupted ($moment), run again" 0 2 web "Done: 2"
    note "  and the queue worker" 2 "$(cat background)"
done

for moment in moved replaced; do
    new_site
    die_at=$moment
    site upgrade
    site rollback
    expect "interrupted ($moment), taken back" 0 1 web "version before again"
    site rollback
    expect "  once" 1 1 web "undone already\|no version to go back to"
    note "  and the queue worker" 1 "$(cat background)"
done

new_site
echo add > plan
site upgrade
expect "a change of the tables is backed up" 0 2 web
note "  and only once" made "$(cat backups)"
site rollback
expect "taken back" 0 1 web "Done: 1"
note "the backup is still the one for the version before" "1 backup-1" "$(cat state/backup_of) $(cat state/backup)"
site rollback
expect "nobody is sent to the backup of an update that lost nothing" 1 1 web "undone already"

new_site
echo 0 > previous
echo breaking > plan
site upgrade
expect "data is not given up unasked" 1 1 web "nothing was changed"
site upgrade --accept-breaking --skip-backup
expect "data is not given up without a backup" 1 1 web "needs a backup"
die_at=data
site upgrade --accept-breaking
expect "giving data up fails halfway" 1 1 web "may not work"
site rollback
expect "no way back after that" 1 1 web "cannot be undone"
note "the version and the backup a restore needs" "1 backup-1" "$(cat state/backup_of) $(cat state/backup)"
echo 1 > broken
site upgrade
expect "run again, although the old version cannot open the home page now" 0 2 web "Done: 2"
site rollback
expect "still no way back, although the second run gave nothing up" 1 2 web "backup-1, for 1"

new_site
echo breaking > plan
site upgrade --backup-confirmed
expect "a backup of your own does not accept the loss" 1 1 web "nothing was changed"
site upgrade --accept-breaking --backup-confirmed
expect "data is given up after a backup of your own" 0 2 web "Done: 2"
note "  and no other one is made" no "$([ -f backups ] && echo yes || echo no)"
site rollback
expect "  which is named when there is no way back" 1 2 web "your own backup, confirmed on .*, for 1"

new_site
echo breaking > plan
die_at=replaced
site upgrade --accept-breaking
printf '1\n2\n' > broken
site rollback
expect "data given up, the new version breaks: no way back" 1 2 next "gave up data"
gives=2
site upgrade
expect "the same broken version does not help" 1 2 next "look at the shop now"
note "still the version from before the data was given up" 1 "$(cat state/backup_of)"
gives=3
site upgrade
expect "a repaired version does" 0 3 web "Done: 3"

[ "$failures" = 0 ] || exit 1
echo "All as expected."
