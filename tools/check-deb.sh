#!/usr/bin/env bash
# Installs a .deb with apt in a fresh container, runs it, then removes it and checks that
# nothing is left. Usage: tools/check-deb.sh <file.deb> <image>   (image: ubuntu:24.04,
# debian:13). DOCKER_CPUS limits the container's cores.
set -euo pipefail

deb=$(realpath "${1:?usage: check-deb.sh file.deb image}")
image=${2:?usage: check-deb.sh file.deb image}
cpus=()
[ -z "${DOCKER_CPUS:-}" ] || cpus=(--cpus "$DOCKER_CPUS")

docker run --rm "${cpus[@]}" -v "$deb":/pkg.deb:ro "$image" bash -euo pipefail -c '
export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y --no-install-recommends /pkg.deb
echo "installed: $(dpkg-query -W -f="\${Version}" cosmic-ext-characters)"

echo "--- version and help"
cosmic-ext-characters --version
cosmic-ext-characters --help
HOME=$(mktemp -d) cosmic-ext-characters keys status || true
# With no desktop to draw on, the program says so and exits.
if XDG_RUNTIME_DIR=$(mktemp -d) cosmic-ext-characters show; then echo "show succeeded with no desktop"; exit 1; fi

echo "--- files"
dpkg -L cosmic-ext-characters | sort > /tmp/files
dpkg-query -W -f="\${Conffiles}" cosmic-ext-characters | awk "NF {print \$1}" > /tmp/conffiles
echo "conffiles: $(tr "\n" " " < /tmp/conffiles)"
for f in /usr/bin/cosmic-ext-characters \
    /etc/xdg/autostart/io.github.prestonbrown.cosmic-ext-characters.desktop \
    /usr/share/applications/io.github.prestonbrown.cosmic-ext-characters.desktop \
    /usr/share/icons/hicolor/scalable/apps/io.github.prestonbrown.cosmic-ext-characters.svg \
    /usr/share/icons/hicolor/symbolic/apps/io.github.prestonbrown.cosmic-ext-characters-symbolic.svg \
    /usr/share/metainfo/io.github.prestonbrown.cosmic-ext-characters.metainfo.xml \
    /usr/share/doc/cosmic-ext-characters/copyright; do
    test -e "$f" || { echo "missing $f"; exit 1; }
done
# Container images drop man pages and most docs from what dpkg unpacks, so these two
# are checked in the package itself.
for f in ./usr/share/man/man1/cosmic-ext-characters.1.gz \
    ./usr/share/doc/cosmic-ext-characters/THIRD-PARTY-LICENSES.md.gz; do
    dpkg-deb -c /pkg.deb | grep " $f\$" > /dev/null || { echo "not in the package: $f"; exit 1; }
done

echo "--- dependencies"
dpkg -s cosmic-ext-characters | grep -E "^(Depends|Recommends|Suggests):"
missing=$(ldd /usr/bin/cosmic-ext-characters | grep "not found" || true)
test -z "$missing" || { echo "unresolved libraries:"; echo "$missing"; exit 1; }

# Leftovers are files from the package that are still on disk. After remove only
# configuration files (conffiles) may stay; after purge nothing may.
leftovers() {
    while read -r f; do
        if [ -f "$f" ] || [ -L "$f" ]; then echo "$f"; fi
    done < /tmp/files
}

echo "--- remove"
apt-get remove -y cosmic-ext-characters
leftovers | sort > /tmp/left
hash -r
if ! command -v cosmic-ext-characters > /dev/null; then echo "binary gone"; else echo "still on PATH"; exit 1; fi
unexpected=$(grep -vxFf /tmp/conffiles /tmp/left || true)
test -z "$unexpected" || { echo "left behind after remove: $unexpected"; exit 1; }
echo "kept after remove (conffiles): $(tr "\n" " " < /tmp/left)"

echo "--- purge"
apt-get purge -y cosmic-ext-characters > /dev/null
left=$(leftovers)
test -z "$left" || { echo "left behind after purge: $left"; exit 1; }
echo "OK $(sed -n "s/^PRETTY_NAME=//p" /etc/os-release)"
'
