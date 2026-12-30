#!/bin/sh
# Tries an image of S-Cart the way a shop owner meets it: a new site is installed and opened, updated to a newer image while it
# is open, and taken back. Everything happens on this computer, in a site of its own that is removed at the end.
#
#   sh deploy/tests/try-release.sh IMAGE [NEWER_IMAGE]
#
# Both images must be on this computer already. TRY_PORT (8098) and TRY_NETWORK (172.30.98) can be changed when they are taken.
# At the end it DELETES the site it made, database included, and nothing else; it refuses to start when a site of that name is
# there already.
set -eu

image=${1:?usage: sh deploy/tests/try-release.sh IMAGE [NEWER_IMAGE]}
newer=${2:-}
port=${TRY_PORT:-8098}
network=${TRY_NETWORK:-172.30.98}
instance=trynewrelease
here=$(cd "$(dirname "$0")" && pwd)
# Git Bash on Windows would rewrite the paths inside the containers.
export MSYS_NO_PATHCONV=1

say() { printf '%s\n' "$*"; }
fail() { printf 'FAILED: %s\n' "$*" >&2; exit 1; }

# Runs a command and shows what it printed only when it fails.
quietly() {
    "$@" > "$work/last.log" 2>&1 || { cat "$work/last.log" >&2; fail "$*"; }
}

if [ -n "$(docker volume ls --quiet --filter "label=com.docker.compose.project=$instance-prod")" ]; then
    fail "there is a site called $instance already. Look at it, remove it yourself, and run this again."
fi

work=$(mktemp -d)
folder=$work/deploy/docker
mkdir -p "$folder"
cp -R "$here/../docker/compose.yaml" "$here/../docker/Caddyfile" "$here/../docker/site.sh" "$here/../docker/switch" "$folder/"
cp "$here/../site-common.sh" "$work/deploy/"
cd "$folder"

# Only the site and the folder made above.
clean_up() {
    code=$?
    [ "$code" -eq 0 ] || docker compose --profile upgrade logs --tail 40 web web-next worker 2> /dev/null || true
    docker compose --profile upgrade down --volumes --remove-orphans > /dev/null 2>&1 || true
    docker image rm "s-cart:$instance" "s-cart:$instance-next" "s-cart:$instance-previous" > /dev/null 2>&1 || true
    cd /
    rm -rf "${work:?}"
    exit "$code"
}
trap clean_up EXIT

# The home page opens, the site says it is well, and it runs image "$1".
check() {
    curl --silent --show-error --fail "http://localhost:$port/" > "$work/home.html" || fail "the home page does not open."
    grep -q '</html>' "$work/home.html" || fail "the home page is not complete."
    docker compose exec -T web s-cart gp247:health web --storefront > /dev/null || fail "the web server is not well."
    runs=$(docker inspect --format '{{.Image}}' "$(docker compose ps --quiet web)")
    [ "$runs" = "$(docker image inspect --format '{{.Id}}' "$1")" ] || fail "another version runs than $1."
}

say "1. A new site with $image"
docker tag "$image" "s-cart:$instance"
docker create --name "$instance-env" --env LOG_LEVEL=error "$image" gp247:env-init --url "http://localhost:$port" --output /app/storage/.env > /dev/null
docker start --attach "$instance-env" > /dev/null || { docker rm --force "$instance-env" > /dev/null; fail "the settings file was not made."; }
docker cp --quiet "$instance-env:/app/storage/.env" .env
docker rm "$instance-env" > /dev/null
cat >> .env <<SETTINGS

SCART_INSTANCE=$instance
SCART_NETWORK=$network
SCART_HTTP_PORT=127.0.0.1:$port
SCART_HTTPS_PORT=127.0.0.1:$((port + 400))
SETTINGS
quietly docker compose run --rm -T web gp247:install --check
quietly docker compose run --rm -T web gp247:install --admin-email owner@example.test --force
quietly docker compose up --detach --no-build --wait
check "$image"
say "   installed and open"

if [ -n "$newer" ]; then
    say "2. Updated to $newer while it is open"
    sh site.sh upgrade --image "$newer"
    check "$newer"
    say "3. Taken back to $image"
    sh site.sh rollback
    check "$image"
fi
say "PASSED"
