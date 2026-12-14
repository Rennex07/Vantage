#!/bin/bash
# Exercise Vantage GTK windows under Debian 13's Xvfb without a real user session.
# This does not validate the native compositor, persistence, authentication or hardware.
set -euo pipefail

if [ -z "${VANTAGE_QA_SOURCE_SHA:-}" ] || [[ ! "$VANTAGE_QA_SOURCE_SHA" =~ ^[0-9a-f]{40}$ ]]; then
    echo "QA source commit must be supplied as a full SHA" >&2
    exit 1
fi
if [ "${1:-}" = "--run" ]; then
    printf "%s\n" "$VANTAGE_QA_SOURCE_SHA" > /evidence/source-commit.txt
    export GDK_BACKEND=x11
    export NO_AT_BRIDGE=1
    export XDG_CONFIG_HOME="$HOME/.config/vantage-qa"
    mkdir -p "$XDG_CONFIG_HOME"
    result=0

    capture_app() {
        label=$1
        display_number=$2
        resolution=$3
        shift 3
        export DISPLAY=":$display_number"
        Xvfb "$DISPLAY" -screen 0 "${resolution}x24" -nolisten tcp >"/evidence/${label}-xvfb.log" 2>&1 &
        xvfb_pid=$!
        for attempt in $(seq 1 30); do
            if xdpyinfo -display "$DISPLAY" >/dev/null 2>&1; then break; fi
            sleep 0.2
        done
        xdpyinfo -display "$DISPLAY" >/dev/null
        "$@" >"/evidence/${label}-app.log" 2>&1 &
        app_pid=$!
        sleep 7
        xwininfo -root -tree >"/evidence/${label}-windows.log" 2>&1 || true
        if ! kill -0 "$app_pid" 2>/dev/null; then
            echo "Application exited before screenshot: $label"
            result=1
        fi
        if ! import -display "$DISPLAY" -window root "/evidence/${label}.png"; then
            echo "Screenshot failed: $label"
            result=1
        fi
        kill "$app_pid" 2>/dev/null || true
        wait "$app_pid" 2>/dev/null || true
        kill "$xvfb_pid" 2>/dev/null || true
        wait "$xvfb_pid" 2>/dev/null || true
        echo "Captured $label at $resolution"
    }

    capture_app display-1280 90 1280x800 /usr/bin/vantage --settings-page display
    capture_app appearance-1280 91 1280x800 /usr/bin/vantage --settings-page appearance
    capture_app controls-1280 92 1280x800 /usr/bin/vantage --settings-page desktop-controls
    capture_app notes-1280 93 1280x800 /usr/bin/vantage --notes
    capture_app notes-800 94 800x600 /usr/bin/vantage --notes
    capture_app task-manager-800 95 800x600 /usr/bin/vantage --task-manager
    exit "$result"
fi

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y --no-install-recommends \
    ca-certificates xvfb x11-utils xdotool imagemagick dbus-x11 procps
apt-get install -y --no-install-recommends /media/vantage_*_amd64.deb
dpkg-query -W -f='Package: ${Package} Version: ${Version} Status: ${Status}\n' vantage | tee /evidence/package-status.log
ldd /usr/bin/vantage > /evidence/binary-dependencies.log
if grep -q 'not found' /evidence/binary-dependencies.log; then
    echo "Unresolved Vantage shared libraries" >&2
    exit 1
fi

useradd -m -s /bin/bash vantageqa
mkdir -p /tmp/vantage-qa-runtime
chown vantageqa:vantageqa /tmp/vantage-qa-runtime /evidence
chmod 0700 /tmp/vantage-qa-runtime
runuser -u vantageqa -- env \
    VANTAGE_QA_SOURCE_SHA="$VANTAGE_QA_SOURCE_SHA" \
    XDG_RUNTIME_DIR=/tmp/vantage-qa-runtime \
    dbus-run-session -- bash /source/installer/qa-gtk-visual.sh --run
