#!/bin/bash
# Build a separate, removable local package. No grant in the normal .deb.
set -euo pipefail
umask 022
export LC_ALL=C
cd "$(dirname "$0")/.."
if [[ $# -ne 1 || ! $1 =~ ^[a-z_][a-z0-9_-]{0,31}$ ]]; then
    echo "Usage: $0 LOCAL_ADMIN_USERNAME" >&2
    exit 2
fi
account=$1
if ! getent -s files passwd "$account" >/dev/null || [[ $(id -u "$account") -eq 0 ]] ||
   ! id -nG "$account" | tr ' ' '\n' | grep -Fxq sudo; then
    echo "Select an existing local non-root administrator in the sudo group." >&2
    exit 2
fi
mkdir -p target dist
dir=$(mktemp -d target/access.XXXXXX)
rule=usr/share/polkit-1/rules.d/50-plumedrop-radio-access.rules
install -d -m755 "$dir/DEBIAN" "$dir/$(dirname "$rule")"
sed "s/@ACCOUNT@/$account/g" packaging/radio-access.rules.in > "$dir/$rule"
chmod 644 "$dir/$rule"
cat > "$dir/DEBIAN/control" <<CONTROL
Package: plumedrop-radio-access
Version: 1
Architecture: all
Installed-Size: $(du -sk "$dir/usr" | cut -f1)
Section: net
Priority: optional
Maintainer: PlumeDrop local build <plumedrop@localhost>
Depends: plumedrop (>= 0.1.2), polkitd
Description: Local PlumeDrop radio authorization for $account
 Allows the active local administrator $account to start the system-installed
 PlumeDrop radio helper without an authentication prompt.
 Remove this package to restore standard authentication.
CONTROL
(cd "$dir" && md5sum "$rule" > DEBIAN/md5sums)
chmod 755 "$dir"
dpkg-deb --root-owner-group --build "$dir" "dist/plumedrop-radio-access_1_all.deb"
(cd dist && sha256sum *.deb > SHA256SUMS)
