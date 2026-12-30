#!/bin/sh
# Removes mia from where it was installed. What mia has stored for you stays; its folder is named
# at the end.
set -eu

prefix=$(cd "$(dirname "$0")/../.." && pwd)
"$prefix/bin/mia" quit --now || true
# Nothing is left that could start when you log in.
rm -f "${XDG_CONFIG_HOME:-$HOME/.config}/autostart/mia.desktop"
while read -r file; do
    rm -f "$prefix/$file"
    # Folders go too, unless something else is in them.
    (cd "$prefix" && rmdir -p "$(dirname "$file")" 2> /dev/null) || true
done < "$prefix/share/mia/files"
rmdir "$prefix" 2> /dev/null || true

echo "Mia is removed. Your bots, sessions and settings are still in $HOME/.mia"
