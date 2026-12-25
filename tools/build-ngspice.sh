#!/bin/sh
# Build the ngspice dreamer-audio is measured against, from its source, into
# a directory of its own:
#
#   tools/build-ngspice.sh PREFIX
#
# The program is then PREFIX/bin/ngspice. CI does this (and keeps the result)
# so that the tests that run a simulation run against the pinned version,
# whatever the runner's packages have. On your own computer the package
# manager's ngspice of the same version does as well: `daudio doctor` says
# which one is found.
#
# The version here is `PINNED` in crates/server/src/sim/ngspice.rs.
set -eu

VERSION=47
SHA256=894e649651f1838a14095e5a5439e7d3aa63e87ede14d283173fda4fcdef675f
# A release moves to old-releases when the next one is out.
URLS="https://downloads.sourceforge.net/project/ngspice/ng-spice-rework/old-releases/$VERSION/ngspice-$VERSION.tar.gz
https://downloads.sourceforge.net/project/ngspice/ng-spice-rework/$VERSION/ngspice-$VERSION.tar.gz"

if [ $# -ne 1 ]; then
    echo "usage: $0 PREFIX" >&2
    exit 2
fi
mkdir -p "$1"
prefix=$(cd "$1" && pwd)

sum() {
    if command -v sha256sum >/dev/null 2>&1; then
        sha256sum "$1" | cut -d' ' -f1
    else
        shasum -a 256 "$1" | cut -d' ' -f1
    fi
}

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
archive="$work/ngspice.tar.gz"

got=no
for url in $URLS; do
    if curl -fsSL --retry 3 --max-time 600 -o "$archive" "$url" \
        && [ "$(sum "$archive")" = "$SHA256" ]; then
        got=yes
        break
    fi
done
if [ "$got" != yes ]; then
    echo "ngspice $VERSION could not be fetched, or is not the file that was expected" >&2
    exit 1
fi

tar -xzf "$archive" -C "$work"
cd "$work/ngspice-$VERSION"
# The program alone: no window, no line editing, one thread.
./configure --prefix="$prefix" --disable-debug --without-x --with-readline=no \
    --disable-openmp >"$work/configure.log" 2>&1 || {
    tail -n 40 "$work/configure.log" >&2
    exit 1
}
jobs=$(getconf _NPROCESSORS_ONLN 2>/dev/null || echo 2)
make -j"$jobs" >"$work/make.log" 2>&1 || {
    tail -n 60 "$work/make.log" >&2
    exit 1
}
make install >"$work/install.log" 2>&1 || {
    tail -n 40 "$work/install.log" >&2
    exit 1
}
"$prefix/bin/ngspice" --version | sed -n '1,4p'
