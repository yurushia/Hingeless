#!/bin/sh
# Plays a Fire Emblem game on one screen: ./play.sh awakening, ./play.sh fates or ./play.sh echoes.
# More options go after it, such as --fullscreen. Without a name it is Awakening.
# Saves, quick saves and screenshots are in data/. Edits to the layout in kits/ show at once.
here=$(dirname "$(readlink -f "$0")")
case "$1" in
  fates) game="Fire Emblem Fates*"; name=fates; shift ;;
  echoes) game="Fire Emblem Echoes*"; name=echoes; shift ;;
  awakening) game="Fire Emblem - Awakening*"; name=awakening; shift ;;
  *) game="Fire Emblem - Awakening*"; name=awakening ;;
esac
file=$(find "$here/../games" -maxdepth 1 -name "$game" \( -name "*.cci" -o -name "*.zcci" -o -name "*.3ds" \) | sort | head -n 1)
[ -n "$file" ] || { echo "There is no $name game in $here/../games"; exit 1; }
exec "$here/bin/hingeless" "$file" --data "$here/data" --kit "$here/kits/fire-emblem-$name.toml" "$@"
