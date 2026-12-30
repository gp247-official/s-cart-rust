#!/bin/sh
# Packs the site for servers without Docker: the binary, its public files and views, the systemd units and the nginx
# sample, all taken from an image that was already built.
#
#   docker build -t s-cart:local -f deploy/docker/Dockerfile .
#   sh deploy/systemd/bundle.sh [image] [folder for the archive]
#
# It writes s-cart-<version>-linux-<architecture>.tar.gz and its .sha256 file. It changes nothing else.
set -eu

image=${1:-s-cart:local}
output=${2:-.}
here=$(cd "$(dirname "$0")" && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/../../Cargo.toml" | head -n 1)
architecture=$(docker image inspect --format '{{.Architecture}}' "$image")
name="s-cart-$version"
archive="$name-linux-$architecture.tar.gz"

work=$(mktemp -d)
container=$(docker create "$image")
# Only the temporary folder and the never started container made above.
trap 'docker rm "$container" > /dev/null; rm -rf "$work"' EXIT

mkdir -p "$output" "$work/$name/resources" "$work/$name/deploy"
output=$(cd "$output" && pwd)
cp "$here"/*.service "$here"/*.target "$here/nginx.conf.example" "$here/site.sh" "$here/../site-common.sh" "$work/$name/deploy/"
cd "$work"
# Git Bash on Windows would rewrite the paths inside the container.
export MSYS_NO_PATHCONV=1
docker cp --quiet "$container:/usr/local/bin/s-cart" "$name/s-cart"
docker cp --quiet "$container:/app/public" "$name/public"
docker cp --quiet "$container:/app/resources/views" "$name/resources/views"
# The site's own folder; the guide puts a link to /var/lib/s-cart/media in its place.
rmdir "$name/public/data"

# The modes are set here because a Windows disk does not keep them.
tar --create --owner=0 --group=0 --numeric-owner --mode=u=rwX,go=rX --exclude="$name/s-cart" --file bundle.tar "$name"
tar --append --owner=0 --group=0 --numeric-owner --mode=755 --file bundle.tar "$name/s-cart"
gzip --stdout bundle.tar > "$output/$archive"
cd "$output"
sha256sum "$archive" > "$archive.sha256"
echo "$output/$archive"
