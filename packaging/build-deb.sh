#!/bin/bash
set -euo pipefail
umask 022
cd "$(dirname "$0")/.."
export RUSTFLAGS="${RUSTFLAGS:---remap-path-prefix=$HOME=/build --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo --remap-path-prefix=$PWD=/plumedrop}"
cargo build --locked --release
bin="${CARGO_TARGET_DIR:-target}/release"
version=$(sed -n 's/^version = "\([^"]*\)"/\1/p' Cargo.toml | head -n 1)
arch=$(dpkg --print-architecture)
mkdir -p target dist
dir=$(mktemp -d target/deb.XXXXXX)
desktop-file-validate packaging/plumedrop.desktop
install -Dm755 "$bin/plumedrop" "$dir/usr/bin/plumedrop"
install -Dm755 "$bin/plumedrop-radio" "$dir/usr/libexec/plumedrop-radio"
install -Dm644 assets/plumedrop.svg "$dir/usr/share/icons/hicolor/scalable/apps/plumedrop.svg"
install -Dm644 packaging/plumedrop.desktop "$dir/usr/share/applications/plumedrop.desktop"
install -Dm644 packaging/org.plumedrop.radio.policy "$dir/usr/share/polkit-1/actions/org.plumedrop.radio.policy"
install -Dm644 packaging/89-plumedrop.conf "$dir/usr/lib/NetworkManager/conf.d/89-plumedrop.conf"
install -Dm644 packaging/10-plumedrop.link "$dir/usr/lib/systemd/network/10-plumedrop.link"
install -Dm644 LICENSE-owly "$dir/usr/share/doc/plumedrop/LICENSE-owly"
python3 packaging/notices.py | gzip -n -9 >"$dir/usr/share/doc/plumedrop/THIRD-PARTY.txt.gz"
install -Dm644 README.md "$dir/usr/share/doc/plumedrop/README.md"
install -Dm755 packaging/reload "$dir/DEBIAN/postinst"
install -Dm755 packaging/reload "$dir/DEBIAN/postrm"
cat > "$dir/DEBIAN/control" <<CONTROL
Package: plumedrop
Version: $version
Architecture: $arch
Installed-Size: $(du -sk "$dir/usr" | cut -f1)
Section: net
Priority: optional
Maintainer: PlumeDrop local build <plumedrop@localhost>
Depends: libc6 (>= 2.35), libfontconfig1, libx11-6, libxkbcommon-x11-0, libxrandr2, libxi6, libxcursor1, pkexec, polkitd, zenity, xdg-utils, libnotify-bin, iproute2, iputils-ping, network-manager, bluez
Recommends: fonts-noto-cjk
Description: PlumeDrop desktop tray for nearby file sharing
 Rust desktop app with a per-session radio helper and AirDrop interoperability.
CONTROL
(cd "$dir" && find usr -type f -print0 | sort -z | xargs -0 md5sum >DEBIAN/md5sums)
chmod 755 "$dir"
dpkg-deb --root-owner-group -Zxz -z4 --build "$dir" "dist/plumedrop_${version}_${arch}.deb"
(cd dist && sha256sum "plumedrop_${version}_${arch}.deb" > SHA256SUMS)
