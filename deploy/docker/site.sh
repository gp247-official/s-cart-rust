#!/bin/sh
# Updates the site of this folder while it stays open, or takes it back to the version before.
#
#   sh site.sh upgrade      sh site.sh rollback      sh site.sh status
#
# Three images are kept: the one that runs, `…-previous`, and `…-next` while an update runs. Backups go to `backups/` and are
# never deleted here. PostgreSQL, Redis and Caddy are not restarted; the script tells when they should be.
set -eu
cd "$(dirname "$0")"
state=.upgrade
new_image=
# shellcheck source=../site-common.sh
. ../site-common.sh

options_of_upgrade='  --image NAME        use this image, already on this server, instead of building or pulling one'

take_option() {
    case $1 in
        --image)
            [ $# -gt 1 ] || fail "--image needs a name."
            new_image=$2
            return 1
            ;;
        *) fail "unknown option $1. See: sh site.sh help" ;;
    esac
}

compose() {
    docker compose --profile upgrade "$@"
}

# Name of the site's image on this server, without `-next`. Compose also lists the images of the services it depends on.
image() {
    name=$(compose config --images web-next | sed -n 's/-next$//p')
    [ -n "$name" ] || fail "compose.yaml does not name the image of web-next."
    printf '%s\n' "$name"
}

# The proxy must know the second web server. It does not when it was started before compose.yaml or the Caddyfile did.
can_move_visitors() {
    compose exec -T proxy sh -c 'test -d /run/switch && grep -q web-next:8000 /etc/caddy/Caddyfile' ||
        fail "Caddy runs with older settings. At a quiet hour run: docker compose up -d --wait && docker compose restart proxy. Then run this again."
}

running_image() {
    container=$(compose ps --quiet web)
    [ -n "$container" ] || fail "the site is not running. Start it with: docker compose up -d --wait"
    docker inspect --format '{{.Image}}' "$container"
}

running_version() {
    docker image inspect --format 'image {{slice .Id 7 19}}, made {{slice .Created 0 16}} UTC' "$(running_image)"
}

# Memory in MB: `memory total`, or `memory free` with what can be given back and the swap. Nothing where the system does not say.
memory() {
    case $1 in
        total) lines='^MemTotal:' ;;
        *) lines='^(MemAvailable|SwapFree):' ;;
    esac
    # SCART_MEMINFO: another file, for deploy/tests/room-to-build.sh.
    awk -v lines="$lines" '$1 ~ lines { sum += $2 } END { if (sum) print int(sum / 1024) }' "${SCART_MEMINFO:-/proc/meminfo}" 2> /dev/null || true
}

# Refuses to build where memory would run out. WHY: the system then ends processes of the open shop, and Docker does not
# always bring them back. Measured: the compiler needs 2.3 GB one part at a time, 3.6 GB with two.
room_to_build() {
    total=$(memory total)
    free=$(memory free)
    [ -n "$total" ] && [ -n "$free" ] || return 0
    jobs=${CARGO_JOBS:-$(sed -n 's/^CARGO_JOBS=//p' .env | tail -n 1 | tr -d "\"'")}
    if [ -z "$jobs" ] && [ "$total" -lt 7500 ]; then
        jobs=1
        export CARGO_JOBS=1
    fi
    if [ "$jobs" = 1 ]; then needed=2800; else needed=4500; fi
    [ "$free" -lt "$needed" ] || return 0
    say "Building the new version here needs about $needed MB of free memory, and $free MB are free. Without it the system would"
    say "shut the shop down in the middle of the build. What helps:"
    [ "$jobs" = 1 ] || say "  - write CARGO_JOBS=1 in .env: slower, but 2800 MB are enough"
    say "  - build the image on another computer, copy it here, and run: sh site.sh upgrade --image NAME"
    say "  - add swap to this server"
    fail "nothing was built, and nothing was changed."
}

get_new_version() {
    old=$(running_image)
    name=$(image)
    if [ -n "$new_image" ]; then
        docker tag "$new_image" "$name-next"
    elif grep -q '^SCART_IMAGE=..*' .env; then
        published=$(sed -n 's/^SCART_IMAGE=//p' .env | tail -n 1 | tr -d "\"'")
        docker pull "$published"
        docker tag "$published" "$name-next"
    else
        room_to_build
        compose build --pull web-next
    fi
    [ "$(docker image inspect --format '{{.Id}}' "$name-next")" != "$old" ] || runs_already "This version"
}

new_version() {
    compose run --rm --no-deps -T web-next "$@"
}

back_up() {
    mkdir -p backups
    needed=$(compose exec -T postgres psql --username=scart --dbname=scart --tuples-only --no-align \
        --command='SELECT pg_database_size(current_database()) / 1024')
    free=$(df -Pk backups | awk 'NR == 2 { print $4 }')
    [ "$free" -gt "$needed" ] || fail "not enough space for the backup: the database has $((needed / 1024)) MB, $((free / 1024)) MB are free."
    file=backups/$(date +%Y-%m-%d-%H%M%S).dump
    compose exec -T postgres pg_dump --username=scart --format=custom --exclude-table-data=sessions \
        --exclude-table-data=cache --exclude-table-data=cache_locks scart > "$file.part" ||
        fail "the backup failed; nothing was changed."
    compose exec -T postgres pg_restore --list < "$file.part" > /dev/null ||
        fail "the backup cannot be read again; nothing was changed."
    mv "$file.part" "$file"
    made_backup=$file
    say "    $file ($(($(wc -c < "$file") / 1024 / 1024 + 1)) MB; all backups: $(du -sh backups | cut -f 1))"
}

keep_running_version() {
    remember old "$(running_image)"
}

has_previous() {
    docker image inspect "$(image)-previous" > /dev/null 2>&1
}

take_previous_version() {
    name=$(image)
    docker tag "$name-previous" "$name-next"
}

start_next() {
    compose up --detach --no-deps --wait web-next
}

next_is_healthy() {
    compose exec -T web-next s-cart gp247:health web --storefront
}

next_log() {
    compose logs --tail 20 web-next >&2 || true
}

remove_next() {
    compose rm --stop --force web-next > /dev/null 2>&1 || true
    docker image rm "$(image)-next" > /dev/null 2>&1 || true
}

visitors_to_next() {
    : > switch/next || return 1
    chmod 644 switch/next
}

visitors_to_web() {
    rm -f switch/next
}

replace_web() {
    name=$(image) || return 1
    docker tag "$(recall old)" "$name-previous" || return 1
    docker tag "$name-next" "$name" || return 1
    compose up --detach --no-deps --wait web
}

put_old_web_back() {
    name=$(image) || return 1
    docker tag "$(recall old)" "$name" || return 1
    compose up --detach --no-deps --wait web
}

web_is_healthy() {
    compose exec -T web s-cart gp247:health web --storefront
}

replace_background() {
    compose up --detach --no-deps --wait worker || return 1
    wait_for_a_quiet_moment
    compose up --detach --no-deps --wait scheduler
}

# Services this script leaves alone although their settings changed with the new version.
tell_what_is_left() {
    changed=
    for service in postgres redis proxy; do
        container=$(compose ps --quiet "$service")
        [ -n "$container" ] || continue
        now=$(docker inspect --format '{{index .Config.Labels "com.docker.compose.config-hash"}}' "$container")
        [ "$(compose config --hash "$service" | cut -d ' ' -f 2)" = "$now" ] || changed="$changed $service"
    done
    if ! compose exec -T proxy cat /etc/caddy/Caddyfile | cmp -s - Caddyfile; then
        changed="$changed Caddyfile"
    fi
    if [ -n "$changed" ]; then
        say "The settings of these changed too:$changed. At a quiet hour run:"
        say "    docker compose up -d --wait && docker compose restart proxy"
        say "The shop is unavailable for a few seconds then."
    fi
}

status() {
    say "Runs: $(running_version)"
    if has_previous && [ "$(recall undo)" = yes ]; then
        say "Way back: sh site.sh rollback"
    else
        say "Way back: only a backup"
    fi
    tell_what_was_given_up
    phase=$(recall phase)
    [ -z "$phase" ] || say "An update was interrupted ($phase). Go on with: sh site.sh upgrade"
    # The names are dates, made by this script.
    # shellcheck disable=SC2012
    latest=$(ls -1 backups/*.dump 2> /dev/null | tail -n 1)
    say "Latest backup: ${latest:-none}"
}

main "$@"
