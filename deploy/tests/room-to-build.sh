#!/bin/sh
# Checks that `docker/site.sh upgrade` never builds a new version the server has too little memory for: the system would end
# the running shop to make room. No site and no Docker are needed; a stand-in for `docker` writes down what it was asked.
#
#   sh deploy/tests/room-to-build.sh
set -eu
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
# Only the temporary folder made above.
trap 'rm -rf "${work:?}"' EXIT
failures=0

mkdir -p "$work/bin" "$work/deploy/docker/switch"
cp "$here/../docker/site.sh" "$work/deploy/docker/"
cp "$here/../site-common.sh" "$work/deploy/"
cat > "$work/bin/docker" << 'STANDIN'
#!/bin/sh
echo "$* | jobs=${CARGO_JOBS:-}" >> "$ASKED"
case "$*" in
    *"config --images"*) echo s-cart:local-next ;;
    *"ps --quiet"*) echo web1 ;;
    "inspect "*) echo sha256:running ;;
    "image inspect "*) echo sha256:new ;;
    # The build itself is not tried: the script stops here, as after a build that failed.
    *" build "*) exit 7 ;;
    *gp247:update*) exit 7 ;;
esac
STANDIN
chmod +x "$work/bin/docker"
cd "$work/deploy/docker"

# upgrade <total MB> <available MB> <free swap MB> <lines of .env> [options]
upgrade() {
    printf 'MemTotal: %s kB\nMemFree: 1 kB\nMemAvailable: %s kB\nSwapTotal: 9 kB\nSwapFree: %s kB\n' \
        $(($1 * 1024)) $(($2 * 1024)) $(($3 * 1024)) > "$work/meminfo"
    printf '%b' "$4" > .env
    shift 4
    rm -rf .upgrade
    : > "$work/asked"
    code=0
    env -u CARGO_JOBS PATH="$work/bin:$PATH" ASKED="$work/asked" SCART_MEMINFO="$work/meminfo" \
        sh site.sh upgrade "$@" > "$work/output" 2>&1 || code=$?
}

# expect <what> <built: yes|no> <jobs it was built with> [text of the answer]
expect() {
    built=no
    jobs=
    if line=$(grep ' build ' "$work/asked"); then
        built=yes
        jobs=${line##*jobs=}
    fi
    if [ "$built" != "$2" ] || [ "$jobs" != "$3" ] || [ "$code" -eq 0 ] || ! grep -q -- "${4:-}" "$work/output"; then
        failures=$((failures + 1))
        printf 'FAILED: %s\n  built %s, jobs "%s", exit %s\n' "$1" "$built" "$jobs" "$code"
        sed 's/^/  | /' "$work/output"
    else
        printf 'ok: %s\n' "$1"
    fi
}

upgrade 3900 1500 0 ''
expect "too little memory: nothing is built, and the owner is told what helps" no '' '--image'
upgrade 3900 3300 0 ''
expect "a server of 4 GB with room compiles one part at a time" yes 1
upgrade 3900 1500 4000 ''
expect "swap counts as room" yes 1
upgrade 3900 3300 0 'CARGO_JOBS=2\n'
expect "two at a time need more than a server of 4 GB has" no '' 'CARGO_JOBS=1'
upgrade 16000 12000 0 ''
expect "a large server decides by itself how many" yes ''
upgrade 16000 12000 0 'CARGO_JOBS=3\n'
expect "a number in .env is kept" yes ''
upgrade 3900 200 0 '' --image s-cart:given
expect "an image made elsewhere needs no room" no ''
upgrade 3900 200 0 'SCART_IMAGE=registry.example.com/s-cart:1\n'
expect "a published image needs no room" no ''

[ "$failures" -eq 0 ] || { printf '%s failed\n' "$failures"; exit 1; }
