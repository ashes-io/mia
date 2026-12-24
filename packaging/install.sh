#!/bin/sh
# Installs mia for one user, or for everyone if you name a prefix:
#   ./install.sh              into ~/.local
#   sudo ./install.sh /usr/local
# To remove it again: sh PREFIX/share/mia/uninstall.sh
set -eu

prefix=${1:-$HOME/.local}
case $prefix in
    # These mean something else in a desktop entry.
    *[\\\"\`\$%\|\&]*) echo "install.sh: mia cannot be started from $prefix" >&2; exit 1 ;;
    /*) ;;
    *) echo "install.sh: the prefix has to be a full path, not $prefix" >&2; exit 1 ;;
esac
cd "$(dirname "$0")"

# The system itself knows best what it lacks.
missing=$(ldd bin/mia 2>&1 | grep 'not found' || true)
if [ -n "$missing" ]; then
    printf 'mia needs something that this system does not have:\n%s\n' "$missing" >&2
    exit 1
fi

while read -r file; do
    mode=644
    case $file in bin/*) mode=755 ;; esac
    install -D -m "$mode" "$file" "$prefix/$file"
done < share/mia/files
sed "s|@PREFIX@|$prefix|g" share/applications/mia.desktop > "$prefix/share/applications/mia.desktop"
# Desktops look into the folder again when its time has changed.
touch "$prefix/share/icons/hicolor"

echo "mia is installed. Start it from the menu of your desktop, or with $prefix/bin/mia"
