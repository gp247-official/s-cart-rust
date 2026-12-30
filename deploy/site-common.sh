# shellcheck shell=sh
# Updates a site while it is open, and takes it back to the version before. Read by `docker/site.sh` and
# `systemd/site.sh`, which say how each step is done there; this file says in which order, and what happens when one fails.
#
# The new version starts beside the old one (`next`), visitors move to it, the usual web server (`web`) is replaced, and
# visitors move back. Afterwards everything looks as before the update. Visitors never wait for a program to start.
#
# Nothing here deletes data. The data is only changed by `gp247:update`, after a backup.

set -eu
# Backups and notes are for the owner of the site only.
umask 077

# Seconds after moving visitors, for requests that were already on their way to the other web server.
SETTLE=2

skip_backup=no
backup_confirmed=no
accept_breaking=no
# File of the backup made by this run.
made_backup=

say() {
    printf '%s\n' "$*"
}

fail() {
    printf 'Stopped: %s\n' "$*" >&2
    exit 1
}

# Notes about an update, one file each, so that an interrupted one can go on. $state is the folder.
remember() {
    printf '%s\n' "$2" > "${state:?}/${1:?}"
}

recall() {
    if [ -f "${state:?}/${1:?}" ]; then cat "${state:?}/${1:?}"; fi
}

forget() {
    rm -f "${state:?}/${1:?}"
}

take_turn() {
    mkdir -p "${state:?}"
    # Released by the system when this script ends, however it ends.
    if command -v flock > /dev/null; then
        exec 9> "${state:?}/lock"
        flock -n 9 || fail "another update of this site is running."
    fi
}

# The number behind "$1" in one line of JSON.
number() {
    sed -n "s/.*\"$1\":\([0-9][0-9]*\).*/\1/p"
}

# What an update gives up, one line each, from its answer in JSON.
losses() {
    tr '{' '\n' | sed -n 's/.*"loses":"\([^"]*\)".*/    - \1/p'
}

# Waits until just after a full minute: the scheduler starts its tasks then, and one that is away misses them.
wait_for_a_quiet_moment() {
    second=$(date +%S)
    second=${second#0}
    if [ "$second" -lt 3 ]; then
        sleep $((3 - second))
    elif [ "$second" -gt 35 ]; then
        sleep $((63 - second))
    fi
}

# For `status`: what an update that gave data up and did not finish left behind.
tell_what_was_given_up() {
    [ "$(recall gave_up)" = yes ] || return 0
    say "An update gave data up and did not finish. Run \`upgrade\` again, or restore the backup made before it: $(recall backup), for $(recall backup_of)"
}

# What to do after a failure while visitors are moved.
ways_on() {
    if [ "$(recall gave_up)" = yes ]; then
        printf '%s' "Run this again, also with a repaired version, or restore the backup."
    elif [ "$(recall direction)" = back ]; then
        printf '%s' "Run this again."
    else
        printf '%s' "Run this again, or \`rollback\`."
    fi
}

# Called when the version to install is the one that runs.
runs_already() {
    # After an update that gave data up and did not finish, it goes through all steps again.
    [ "$(recall gave_up)" != yes ] || return 0
    remove_next
    say "$1 runs already; nothing to do."
    exit 0
}

upgrade() {
    take_turn
    phase=$(recall phase)
    # Without a way back, a version that does not run may only be left for a repaired one.
    if [ "$phase" = switching ] && [ "$(recall gave_up)" = yes ] && ! { start_next && next_is_healthy; }; then
        say "The version of the interrupted update does not open its home page. Starting again with the version you give now."
        forget phase
        phase=
    fi
    if [ -n "$phase" ]; then
        say "Going on with the update that was interrupted. A version named now is not used: run this once more for that."
        go_on
        return
    fi
    if [ "$accept_breaking" = yes ] && [ "$skip_backup" = yes ] && [ "$backup_confirmed" = no ]; then
        fail "--accept-breaking needs a backup; leave out --skip-backup, or make a backup yourself and say so with --backup-confirmed."
    fi
    can_move_visitors
    # An update that gave data up and did not finish can be the reason; then only a finished one helps.
    [ "$(recall gave_up)" = yes ] || web_is_healthy ||
        fail "the site does not open its home page now. Repair it first, so that there is something to go back to."
    remove_next

    say "1/6 Getting the new version"
    get_new_version
    plan=$(new_version gp247:update --check --backup-confirmed --json) ||
        fail "the new version cannot work with this site; nothing was changed. $(printf '%s' "$plan" | tail -n 1)"
    pending=$(printf '%s' "$plan" | number pending_count)
    breaking=$(printf '%s' "$plan" | number breaking_count)
    [ -n "$pending" ] && [ -n "$breaking" ] || fail "the new version did not say what it will change; nothing was changed."
    if [ "$breaking" -gt 0 ] && [ "$accept_breaking" = no ]; then
        remove_next
        say "This update gives up:"
        printf '%s\n' "$plan" | losses
        fail "nothing was changed. Without a backup there is no way back from this update. To accept that, run it again with --accept-breaking; it makes the backup first."
    fi

    if [ "$pending" -eq 0 ]; then
        say "2/6 No change to the tables, so no backup is needed"
    elif [ "$backup_confirmed" = yes ]; then
        say "2/6 No backup here; you confirmed that you made one yourself"
        made_backup="your own backup, confirmed on $(date '+%Y-%m-%d %H:%M')"
    elif [ "$skip_backup" = yes ]; then
        say "2/6 No backup, as you asked"
    else
        say "2/6 Backing up the database"
        back_up
    fi
    # What a restore needs. After an update that gave data up, the first try decides: later ones start from its leftovers.
    if [ "$(recall gave_up)" != yes ]; then
        keep_running_version
        # These two belong together; `old` is written again when the update is taken back.
        if [ -n "$made_backup" ]; then
            remember backup "$made_backup"
            remember backup_of "$(recall old)"
        else
            forget backup
            forget backup_of
        fi
    fi

    say "3/6 Updating the data; visitors still see the old version"
    # The version before the running one was never meant to work with the new data.
    remember undo no
    if [ "$breaking" -gt 0 ]; then
        # Kept until an update is finished: when this one stops halfway, the next try finds nothing left to give up.
        remember gave_up yes
        new_version gp247:update --backup-confirmed ||
            fail "the data was not updated completely. The old version is still running, but it may not work with what was changed. Read the message above, repair the cause and run this again, or restore the backup."
    else
        new_version gp247:update ||
            fail "the data was not updated completely. The old version is still running. Repair the cause and run this again."
    fi
    if [ "$(recall gave_up)" = yes ]; then remember way_back no; else remember way_back yes; fi
    remember direction forward
    move_visitors
}

rollback() {
    take_turn
    case $(recall phase) in
        switching)
            if [ "$(recall direction)" = back ]; then
                say "Going on with the way back that was interrupted."
                go_on
                return
            fi
            [ "$(recall undo)" = yes ] || fail "the update gave up data the version before needs. Go on with \`upgrade\`, or restore the backup."
            say "Taking the interrupted update back"
            can_move_visitors
            # Visitors wait on the new version, when it runs, until the old one is back.
            if start_next && next_is_healthy && visitors_to_next; then
                sleep "$SETTLE"
                meanwhile="Visitors are served by the new one."
            else
                meanwhile="No web server runs now. Run \`upgrade\` to go on with the new version, or restore the backup."
            fi
            if ! { put_old_web_back && web_is_healthy; }; then
                fail "the version before does not open its home page either. $meanwhile"
            fi
            visitors_to_web || fail "the proxy in front of the site refused the change. Repair it, then run this again."
            sleep "$SETTLE"
            remove_next
            replace_background || fail "visitors are on the version before, but the queue worker or the scheduler does not run. Run this again."
            forget phase
            remember undo no
            remember direction back
            say "Visitors see the version before again. The data keeps what the update added; that does no harm."
            return
            ;;
        background)
            go_on
            ;;
    esac
    can_move_visitors
    has_previous || fail "there is no version to go back to."
    if [ "$(recall undo)" != yes ]; then
        [ "$(recall direction)" != back ] ||
            fail "the last update was undone already, and only one step back is possible. \`upgrade\` brings the newer version again."
        fail "the last update cannot be undone: it gave up data the version before needs. Restore the backup made before it instead: $(recall backup), for $(recall backup_of)"
    fi
    say "1/6 Taking the version before"
    take_previous_version
    say "2/6 and 3/6 The data stays as it is: the version before works with it"
    # One step back only: the version left now is the newer one.
    remember way_back no
    remember direction back
    keep_running_version
    move_visitors
}

# From here on visitors are never without a web server: when a step fails, they stay where they are.
move_visitors() {
    say "4/6 Starting the other version beside the running one"
    if ! { start_next && next_is_healthy; }; then
        next_log
        remove_next
        [ "$(recall gave_up)" != yes ] ||
            fail "the other version does not open the home page. Visitors are still on the version that ran before, but the data it needs was given up: look at the shop now. Repair the cause and run this again, or restore the backup."
        fail "the other version does not open the home page. Visitors did not notice; they are still on the version that ran before."
    fi
    remember phase switching
    remember undo "$(recall way_back)"
    go_on
}

go_on() {
    if [ "$(recall phase)" = switching ]; then
        say "5/6 Moving visitors"
        if ! { start_next && next_is_healthy; }; then
            next_log
            fail "the other version stopped. $(ways_on)"
        fi
        visitors_to_next || fail "the proxy in front of the site refused the change. Visitors are still on the version that ran before."
        sleep "$SETTLE"
        if ! { replace_web && web_is_healthy; }; then
            fail "the usual web server does not start with the other version. Visitors are served by the one beside it. $(ways_on)"
        fi
        visitors_to_web || fail "the proxy in front of the site refused the change. Visitors are served by the web server beside the usual one. Repair the proxy, then run this again."
        sleep "$SETTLE"
        remember phase background
    fi
    say "6/6 Restarting the background processes; a running job is finished first, which can take 4 minutes"
    remove_next
    replace_background || fail "visitors are on the other version, but the queue worker or the scheduler does not run. Run this again."
    forget phase
    forget gave_up
    say "Done: $(running_version)"
    tell_what_is_left
}

usage() {
    # shellcheck disable=SC2154 # set by the script that reads this file
    cat << TEXT
Usage: $0 upgrade [options]   update the site while it stays open
       $0 rollback            go back to the version before, once; the data is not changed
       $0 status              what runs, and whether there is a way back

Options of upgrade:
$options_of_upgrade
  --backup-confirmed  you have just backed up the database yourself; for a database this script cannot reach
  --skip-backup       do not back up the database
  --accept-breaking   allow an update that gives up data; without this option it only says which
TEXT
}

main() {
    command=${1:-}
    [ $# -eq 0 ] || shift
    while [ $# -gt 0 ]; do
        case $1 in
            --skip-backup) skip_backup=yes ;;
            --backup-confirmed) skip_backup=yes backup_confirmed=yes ;;
            --accept-breaking) accept_breaking=yes ;;
            *) take_option "$@" || shift ;;
        esac
        shift
    done
    case $command in
        upgrade | rollback | status) "$command" ;;
        help | --help | -h) usage ;;
        *)
            usage >&2
            exit 2
            ;;
    esac
}
