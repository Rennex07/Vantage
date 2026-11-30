#!/bin/sh
# Run from a logged-in Vantage desktop on the installed disposable QA guest.
# Usage: qa-guest.sh EXPECTED_12_CHAR_COMMIT TIMEZONE online|offline
set -u
[ "$#" -eq 3 ] || { echo "Usage: $0 COMMIT TIMEZONE online|offline" >&2; exit 2; }
revision=$1
zone=$2
network=$3
case "$revision" in *[!0-9a-f]*|'') exit 2;; esac
[ "${#revision}" -eq 12 ] || exit 2
case "$network" in online|offline) ;; *) exit 2;; esac
[ "$(id -u)" -ne 0 ] || { echo "Run as the desktop user, not root." >&2; exit 2; }
failed=0
check() {
    name=$1
    shift
    if "$@"; then printf 'PASS %s\n' "$name"
    else printf 'FAIL %s\n' "$name"; failed=1; fi
}
equals() { [ "$1" = "$2" ]; }
root_source=$(findmnt -n -o SOURCE /)
root_fs=$(findmnt -n -o FSTYPE /)
printf 'Root: %s (%s)\n' "$root_source" "$root_fs"
check installed_disk test -b "$root_source"
check installed_filesystem equals "$root_fs" ext4
version=$(dpkg-query -W -f='${Version}' vantage)
status=$(dpkg-query -W -f='${Status}' vantage)
printf 'Package: %s (%s)\n' "$version" "$status"
check package_installed equals "$status" 'install ok installed'
check package_revision equals "$version" "0.1.0~experimental+git$revision"
check package_binary test -x /usr/bin/vantage
check session_entry test -r /usr/share/wayland-sessions/vantage.desktop
check display_manager systemctl is-active --quiet lightdm.service
session=${XDG_SESSION_ID:-}
if [ -n "$session" ]; then
    property() { loginctl show-session "$session" --property="$1" --value; }
    check session_owner equals "$(property User)" "$(id -u)"
    check session_active equals "$(property Active)" yes
    check session_local equals "$(property Remote)" no
    check session_wayland equals "$(property Type)" wayland
    check session_service equals "$(property Service)" lightdm
    printf 'Session: %s; VT: %s\n' "$session" "$(property VTNr)"
else
    printf 'FAIL desktop_session_missing\n'; failed=1
fi
check compositor pgrep -u "$(id -u)" -x vantage
check timezone equals "$(timedatectl show -p Timezone --value)" "$zone"
check timesync_enabled systemctl is-enabled --quiet systemd-timesyncd.service
check timesync_active systemctl is-active --quiet systemd-timesyncd.service
synced=$(timedatectl show -p NTPSynchronized --value)
printf 'NTPSynchronized: %s\n' "$synced"
if [ "$network" = online ]; then
    check clock_synchronized equals "$synced" yes
    timedatectl timesync-status || :
else
    printf 'SKIP clock_synchronized (offline installation)\n'
fi
printf 'NOTE: session checks verify an active login, not password rejection or lock/unlock.\n'
exit "$failed"
