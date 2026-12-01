#!/bin/sh
set -eu

# clock-setup invokes tzsetup after anna installs Debian's original udeb.
# Keep its translated choices and preseeding, and show single-zone countries
# at the default installer priority.
temp=$(mktemp /run/vantage-tzsetup.XXXXXX)
trap 'rm -f "$temp"' EXIT
sed '
    s/^\([[:space:]]*\)priority=medium$/\1priority=high/
    /^[[:space:]]*zone=$(grep /a\
	zone=${zone:-UTC}
' /usr/sbin/tzsetup > "$temp"
/bin/sh "$temp" "$@"
