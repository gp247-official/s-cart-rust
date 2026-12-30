#!/bin/sh
# Updates the site of this server while it stays open, or takes it back to the version before. For the installation with
# systemd and nginx (docs/install/systemd.en.md). Take the script of the new version:
#
#   sudo sh site.sh upgrade s-cart-1.1.0-linux-amd64.tar.gz
#   sudo sh site.sh rollback
#   sudo sh site.sh status
#
# Backups go to /var/backups/s-cart, unpacked versions stay in /opt/s-cart/releases; neither is ever deleted here.
set -eu
here=$(cd "$(dirname "$0")" && pwd)
base=/opt/s-cart
state=$base/.upgrade
data=/var/lib/s-cart
settings=/etc/s-cart/s-cart.env
backups=/var/backups/s-cart
upstream=/etc/nginx/s-cart-upstream
next_port=8001
new_archive=
# In an unpacked version the two scripts are next to each other; in the source they are one folder apart.
common=$here/site-common.sh
[ -f "$common" ] || common=$here/../site-common.sh
# shellcheck source=../site-common.sh
. "$common"

options_of_upgrade='  ARCHIVE             the new version, s-cart-<version>-linux-<architecture>.tar.gz; its .sha256 file is checked'

take_option() {
    case $1 in
        -*) fail "unknown option $1. See: sh site.sh help" ;;
        *)
            [ -z "$new_archive" ] || fail "only one archive can be given."
            new_archive=$1
            ;;
    esac
}

# The value of "$1" in the settings file.
setting() {
    sed -n "s/^$1=//p" "$settings" | tail -n 1 | sed "s/^[\"']//; s/[\"']\$//"
}

web_port() {
    port=$(setting SERVER_PORT)
    printf '%s' "${port:-8000}"
}

# Points the link $base/$1 at folder "$2" in one step, so that there is no moment without it.
point() {
    ln -sfn "$2" "${base:?}/.$1.new" || return 1
    mv -fT "${base:?}/.$1.new" "${base:?}/$1"
}

# Runs the binary in folder "$1" as the site does.
as_site() {
    folder=$1
    shift
    (cd "$folder" && runuser -u s-cart -- env "$@")
}

# Waits up to a minute for the home page of the version in folder "$1" on port "$2".
opens() {
    tries=0
    until answer=$(as_site "$1" SERVER_PORT="$2" LOG_LEVEL=error ./s-cart gp247:health web --storefront 2>&1); do
        tries=$((tries + 1))
        if [ "$tries" -ge 20 ]; then
            printf '%s\n' "$answer" >&2
            return 1
        fi
        sleep 2
    done
}

running_version() {
    basename "$(readlink -f "$base/current")"
}

get_new_version() {
    [ -n "$new_archive" ] || fail "name the archive of the new version: sh site.sh upgrade s-cart-<version>-linux-<architecture>.tar.gz"
    [ -f "$new_archive" ] || fail "there is no file $new_archive."
    [ -f "$new_archive.sha256" ] || fail "there is no $new_archive.sha256 to check the archive with."
    [ "$(sha256sum < "$new_archive" | cut -d ' ' -f 1)" = "$(cut -d ' ' -f 1 "$new_archive.sha256")" ] ||
        fail "the archive is damaged or was changed; get it again."
    version=$(tar --list --gzip --file "$new_archive" | head -n 1 | cut -d / -f 1)
    case $version in
        s-cart-*) ;;
        *) fail "this is not an archive of S-Cart." ;;
    esac
    [ "$version" != "$(running_version)" ] || runs_already "Version $version"
    (umask 022 && tar --extract --gzip --file "$new_archive" --directory "$base/releases" --no-same-owner) ||
        fail "the new version could not be unpacked into $base/releases, where $(($(df -Pk "$base/releases" | awk 'NR == 2 { print $4 }') / 1024)) MB are free." \
            "Visitors still have the version that runs. Make room if the disk is full, then run the same command again."
    folder=$base/releases/$version
    ln -sfn "$data/storage" "$folder/storage"
    ln -sfn "$data/media" "$folder/public/data"
    ln -sfn "$settings" "$folder/.env"
    point next "$folder"
}

new_version() {
    as_site "$base/next" ./s-cart "$@"
}

back_up() {
    # postgres://user:password@host:port/name?options
    url=$(setting DATABASE_URL)
    place=${url##*@}
    server=${place%%/*}
    host=${server%%:*}
    port=${server#"$host"}
    port=${port#:}
    port=${port:-5432}
    name=${place#*/}
    name=${name%%\?*}
    case $host in
        localhost | 127.0.0.1) ;;
        *) fail "the database is on another machine ($host). Back it up there, then run this again with --backup-confirmed." ;;
    esac
    mkdir -p "$backups"
    needed=$(runuser -u postgres -- psql --port="$port" --dbname="$name" --tuples-only --no-align \
        --command='SELECT pg_database_size(current_database()) / 1024')
    free=$(df -Pk "$backups" | awk 'NR == 2 { print $4 }')
    [ "$free" -gt "$needed" ] || fail "not enough space for the backup: the database has $((needed / 1024)) MB, $((free / 1024)) MB are free."
    file=$backups/$(date +%Y-%m-%d-%H%M%S).dump
    runuser -u postgres -- pg_dump --port="$port" --format=custom --exclude-table-data=sessions --exclude-table-data=cache \
        --exclude-table-data=cache_locks "$name" > "$file.part" || fail "the backup failed; nothing was changed."
    pg_restore --list "$file.part" > /dev/null || fail "the backup cannot be read again; nothing was changed."
    mv "$file.part" "$file"
    made_backup=$file
    say "    $file ($(($(wc -c < "$file") / 1024 / 1024 + 1)) MB; all backups: $(du -sh "$backups" | cut -f 1))"
}

keep_running_version() {
    remember old "$(readlink -f "$base/current")"
}

has_previous() {
    [ -x "$base/previous/s-cart" ]
}

take_previous_version() {
    point next "$(readlink -f "$base/previous")"
}

start_next() {
    # The units belong to the version that runs next.
    cp "$base"/next/deploy/*.service "$base"/next/deploy/*.target /etc/systemd/system/ || return 1
    systemctl daemon-reload || return 1
    systemctl start s-cart-web-next
}

next_is_healthy() {
    # Its own unit must run too: something else could answer on that port.
    opens "$base/next" "$next_port" && systemctl is-active --quiet s-cart-web-next
}

next_log() {
    journalctl --unit s-cart-web-next --lines 20 --no-pager >&2 || true
}

remove_next() {
    systemctl stop s-cart-web-next 2> /dev/null || true
}

# The line for nginx that sends visitors to port "$1", and to port "$2" when nothing answers there.
#
# Both are always named: after a reload nginx keeps the connections that are open, with the old settings, for as long as the
# browser holds them. Those visitors too must reach the web server that runs. `max_fails=0`: a web server that is restarted
# is asked again at once, not after ten seconds.
servers() {
    printf 'server 127.0.0.1:%s max_fails=0; server 127.0.0.1:%s max_fails=0 backup;' "$1" "$2"
}

# Sends visitors to port "$1" first and "$2" second.
tell_nginx() {
    # With a full disk these fail, and the file nginx reads stays as it was.
    cp "$upstream" "$upstream.before" || return 1
    printf '%s\n' "$(servers "$1" "$2")" > "$upstream.new" || return 1
    chmod 644 "$upstream.new" || return 1
    mv -f "$upstream.new" "$upstream" || return 1
    if answer=$(nginx -t 2>&1) && nginx -s reload 2> /dev/null; then
        return 0
    fi
    printf '%s\n' "$answer" >&2
    mv -f "$upstream.before" "$upstream"
    return 1
}

visitors_to_next() {
    tell_nginx "$next_port" "$(web_port)"
}

visitors_to_web() {
    tell_nginx "$(web_port)" "$next_port"
}

replace_web() {
    point previous "$(recall old)" || return 1
    point current "$(readlink -f "$base/next")" || return 1
    systemctl restart s-cart-web
}

put_old_web_back() {
    point current "$(recall old)" || return 1
    cp "$base"/current/deploy/*.service "$base"/current/deploy/*.target /etc/systemd/system/ || return 1
    systemctl daemon-reload || return 1
    systemctl restart s-cart-web
}

web_is_healthy() {
    opens "$base/current" "$(web_port)"
}

replace_background() {
    systemctl restart s-cart-worker || return 1
    wait_for_a_quiet_moment
    systemctl restart s-cart-scheduler
}

tell_what_is_left() {
    say "Files you added to $base/current/public yourself (ads.txt, …) are still in the old folder: $(recall old)/public"
}

status() {
    say "Runs: $(running_version)"
    if has_previous && [ "$(recall undo)" = yes ]; then
        say "Way back: to $(basename "$(readlink -f "$base/previous")"), with: sudo sh site.sh rollback"
    else
        say "Way back: only a backup"
    fi
    tell_what_was_given_up
    phase=$(recall phase)
    [ -z "$phase" ] || say "An update was interrupted ($phase). Go on with: sudo sh site.sh upgrade"
    # The names are dates, made by this script.
    # shellcheck disable=SC2012
    latest=$(ls -1 "$backups"/*.dump 2> /dev/null | tail -n 1)
    say "Latest backup: ${latest:-none}"
}

can_move_visitors() {
    [ -f "$upstream" ] ||
        fail "nginx is not prepared for updates. Create $upstream with the line \`$(servers "$(web_port)" "$next_port")\` and replace the server in the upstream block of your nginx configuration by: include $upstream;"
    grep -rqs "include $upstream;" /etc/nginx || fail "no nginx configuration contains the line: include $upstream;"
    [ "$(web_port)" != "$next_port" ] ||
        fail "port $next_port is needed for the second web server. Choose another SERVER_PORT in $settings, such as 8000."
}

case ${1:-} in
    upgrade | rollback | status)
        [ "$(id -u)" = 0 ] || fail "run this with sudo."
        [ -L "$base/current" ] || fail "there is no S-Cart in $base."
        ;;
esac
main "$@"
