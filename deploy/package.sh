#!/bin/sh
# Makes what a release consists of for the processor of this computer, and tries it first: the image, the archive for servers
# without Docker, and a checksum for each. It publishes nothing.
#
#   sh deploy/package.sh [FOLDER] [IMAGE_BEFORE]
#
# FOLDER is `packages` by default. With IMAGE_BEFORE, an image already on this computer, updating from it and going back are tried
# too. CARGO_JOBS limits the parallel compilations, as in the installation guide.
set -eu
output=${1:-packages}
before=${2:-}
here=$(cd "$(dirname "$0")" && pwd)
mkdir -p "$output"
output=$(cd "$output" && pwd)
version=$(sed -n 's/^version = "\(.*\)"$/\1/p' "$here/../Cargo.toml" | head -n 1)
image=s-cart:$version

docker build --pull --tag "$image" --file "$here/docker/Dockerfile" --build-arg "CARGO_JOBS=${CARGO_JOBS:-}" "$here/.."
sh "$here/tests/try-release.sh" "$image"
[ -z "$before" ] || sh "$here/tests/try-release.sh" "$before" "$image"

sh "$here/systemd/bundle.sh" "$image" "$output"
cd "$output"
file=s-cart-$version-docker-$(docker image inspect --format '{{.Architecture}}' "$image").tar.gz
docker save "$image" | gzip > "$file"
sha256sum "$file" > "$file.sha256"
cat "s-cart-$version-"*.sha256
