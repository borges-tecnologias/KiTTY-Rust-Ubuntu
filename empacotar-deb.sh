#!/usr/bin/env bash
# Compila e gera o pacote .deb na pasta do projeto.
set -euo pipefail
cd "$(dirname "$0")"

cargo build --release --locked
bin="${CARGO_TARGET_DIR:-target}/release/kitty"
versao=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
arq=$(dpkg --print-architecture)
saida="kitty-rust_${versao}_${arq}.deb"

tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT
raiz="$tmp/raiz"
doc="$raiz/usr/share/doc/kitty-rust"

# O nome do executável também define o WM_CLASS no X11: não use "kitty".
install -Dm755 "$bin" "$raiz/usr/bin/kitty-rust"
install -Dm644 assets/linux/kitty-rust.desktop -t "$raiz/usr/share/applications"
install -Dm644 assets/linux/kitty-rust.png -t "$raiz/usr/share/icons/hicolor/256x256/apps"
install -Dm644 LICENSE "$doc/copyright"
install -Dm644 assets/fonts/LICENSE-*.txt README.md CHANGELOG.md -t "$doc"

# Bibliotecas ligadas ao executável, com a versão mínima deste sistema.
mkdir "$tmp/debian"
printf 'Source: kitty-rust\n\nPackage: kitty-rust\nArchitecture: any\n' > "$tmp/debian/control"
ligadas=$(cd "$tmp" && dpkg-shlibdeps -O raiz/usr/bin/kitty-rust | sed -n 's/^shlibs:Depends=//p')
[ -n "$ligadas" ]
# Estas são abertas só na execução, e o dpkg-shlibdeps não as enxerga.
abertas="libdbus-1-3, libegl1, libfontconfig1, libgl1, libgl1-mesa-dri, libx11-6, libx11-xcb1, libxcb1, libxcursor1, libxi6, libxkbcommon0, libxkbcommon-x11-0, libxrender1"

mkdir "$raiz/DEBIAN"
cat > "$raiz/DEBIAN/control" <<FIM
Package: kitty-rust
Version: $versao
Architecture: $arq
Maintainer: Israel <kitty-rust@localhost>
Installed-Size: $(du -sk "$raiz/usr" | cut -f1)
Depends: $ligadas, $abertas, curl, pkexec
Recommends: gnome-keyring | kwalletmanager, xdg-desktop-portal
Section: net
Priority: optional
Description: Cliente SSH, Telnet, Raw e serial
 Abas, favoritos, arquivos por SFTP, túneis e proxy, em português e inglês.
 Reescrita independente em Rust, inspirada no KiTTY e no PuTTY.
FIM

chmod -R u=rwX,go=rX "$raiz"
dpkg-deb --root-owner-group --build "$raiz" "$saida"
