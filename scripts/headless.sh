#!/usr/bin/env bash
# Runs a command inside a private, invisible GNOME desktop: its own D-Bus, PipeWire and compositor, so tests can click,
# type and capture without touching the real screen.
#   scripts/headless.sh <command...>
# Env: SIZE=1280x800  SCALE=1.25 (as in Settings > Displays)  DIVE_KEEP=1 keeps the logs. $HOME stays the real one (the AI CLI is signed in there), but commands
# the agent runs get a private one.
set -euo pipefail
repo=$(cd "$(dirname "$0")/.." && pwd)
real_home=$HOME
rt=$(mktemp -d "/tmp/dvhl-$(id -u)-XXXXXX")   # short path: unix sockets are limited to 108 bytes
chmod 700 "$rt"
leftovers() { local e; for e in /proc/[0-9]*/environ; do [ -O "$e" ] && grep -qsF "XDG_RUNTIME_DIR=$rt/run" "$e" && { e=${e%/environ}; echo "${e#/proc/}"; }; done; true; }
cleanup() { kill $(leftovers) 2>/dev/null || true; for _ in 1 2 3 4 5 6; do [ -z "$(leftovers)" ] && break; sleep 0.3; done; kill -9 $(leftovers) 2>/dev/null || true; [ -n "${DIVE_KEEP:-}" ] && echo "headless: logs kept in $rt" >&2 || { rm -rf -- "$rt" 2>/dev/null || { sleep 0.5; rm -rf -- "$rt" 2>/dev/null; } || true; }; }
trap cleanup EXIT
# A run that was killed outright can't clean up after itself, so the next one does.
echo $$ >"$rt/owner"
for old in $(find /tmp -maxdepth 1 -user "$(id -u)" -name "dvhl-$(id -u)-*" -mmin +2); do
  kill -0 "$(cat "$old/owner" 2>/dev/null || echo x)" 2>/dev/null || (rt=$old; DIVE_KEEP=; cleanup)
done
mkdir -p "$rt/home/.local/share/gnome-shell/extensions" "$rt/run"
chmod 700 "$rt/run"
if [ -f "$repo/shell-extension/metadata.json" ]; then
  uuid=$(sed -n 's/.*"uuid": *"\([^"]*\)".*/\1/p' "$repo/shell-extension/metadata.json")
  cp -r "$repo/shell-extension" "$rt/home/.local/share/gnome-shell/extensions/$uuid"
fi
unset PULSE_SERVER DISPLAY WAYLAND_DISPLAY XAUTHORITY GNOME_SETUP_DISPLAY  # all of them lead to the real desktop
unset PIPEWIRE_REMOTE PIPEWIRE_RUNTIME_DIR PULSE_RUNTIME_PATH AT_SPI_BUS_ADDRESS  # so would these, where they are set
unset NO_AT_BRIDGE  # handed down by a terminal inside an Electron app; programs started with it can't be read
# For a test of an AI CLI whose sign-in is in the keyring, which is on the real session bus.
export REAL_DBUS=${DBUS_SESSION_BUS_ADDRESS:-}
export REAL_HOME=$real_home XDG_RUNTIME_DIR="$rt/run" XDG_CONFIG_HOME="$rt/home/.config" XDG_DATA_HOME="$rt/home/.local/share" \
  XDG_STATE_HOME="$rt/home/.local/state" XDG_CACHE_HOME="$rt/home/.cache" XDG_PICTURES_DIR="$rt/home/Pictures" DIVE_SHELL_LOG="$rt/shell.log" DIVE_UUID="${uuid:-}" SIZE="${SIZE:-1280x800}" \
  DIVE_HEADLESS=1 DIVE_RUN_HOME="$rt/home" LIBVA_MESSAGING_LEVEL=0
# The private WirePlumber must leave the real sound cards, Bluetooth and cameras alone; opening them breaks the real desktop's audio.
mkdir -p "$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d"
# GNOME goes by this file, not by XDG_PICTURES_DIR: without it a screenshot taken here would land in the real home.
for d in DESKTOP DOWNLOAD TEMPLATES PUBLICSHARE DOCUMENTS MUSIC PICTURES VIDEOS; do echo "XDG_${d}_DIR=\"$rt/home/${d:0:1}$(tr '[:upper:]' '[:lower:]' <<<"${d:1}")\""; done >"$XDG_CONFIG_HOME/user-dirs.dirs"
printf 'wireplumber.profiles = { main = { %s } }\n' "$(printf 'monitor.%s = disabled ' alsa alsa-midi bluez bluez-midi v4l2 libcamera)" \
  >"$XDG_CONFIG_HOME/wireplumber/wireplumber.conf.d/no-hardware.conf"
# Nor the speakers on the network: PipeWire would find AirPlay ones and offer them as outputs here.
mkdir -p "$XDG_CONFIG_HOME/pipewire/pipewire.conf.d"
echo 'context.properties = { module.raop = false }' >"$XDG_CONFIG_HOME/pipewire/pipewire.conf.d/no-network.conf"
dbus-run-session -- bash -c '
  pipewire >"$XDG_RUNTIME_DIR/../pw.log" 2>&1 & p1=$!
  wireplumber >"$XDG_RUNTIME_DIR/../wp.log" 2>&1 & p2=$!
  pipewire-pulse >/dev/null 2>&1 & p6=$!
  # Tests play into a silent output, never into the real speakers.
  (for _ in $(seq 50); do pactl load-module module-null-sink sink_name=quiet >/dev/null 2>&1 && break; sleep 0.1; done; pactl set-default-sink quiet) & p7=$!
  HOME="$XDG_RUNTIME_DIR/../home" gsettings set org.gnome.desktop.interface toolkit-accessibility true
  if [ -n "$DIVE_UUID" ]; then gsettings set org.gnome.shell enabled-extensions "[\"$DIVE_UUID\"]"; fi
  ATSPI_DBUS_IMPLEMENTATION=dbus-daemon /usr/libexec/at-spi-bus-launcher --launch-immediately >/dev/null 2>&1 & p4=$!
  # The private accessibility bus may not start its own registry (SELinux), so start it here, before the shell: one that comes
  # up after it sometimes never learns of it. GetAddress answers with the address inside (quote) and (quote,).
  gdbus wait --session --timeout 5 org.a11y.Bus
  /usr/libexec/at-spi2-registryd >/dev/null 2>&1 & p5=$!
  a11y=$(gdbus call --session -d org.a11y.Bus -o /org/a11y/bus -m org.a11y.Bus.GetAddress)
  a11y=${a11y#??}; gdbus wait --address "${a11y%???}" --timeout 5 org.a11y.atspi.Registry
  # The pointer starts in the top-left corner, so the first move would open the overview.
  gsettings set org.gnome.desktop.interface enable-hot-corners false
  # Files starts the search index, which would go through all of the real home.
  gsettings set org.freedesktop.Tracker3.Miner.Files index-recursive-directories "[]" 2>/dev/null; gsettings set org.freedesktop.Tracker3.Miner.Files index-single-directories "[]" 2>/dev/null
  gsettings set org.gnome.shell welcome-dialog-last-shown-version 999
  # Its volume control crashes later on if it has to look for the sound server twice.
  wait $p7
  gnome-shell --headless --virtual-monitor "$SIZE" --wayland-display dive-0 >"$DIVE_SHELL_LOG" 2>&1 & p3=$!
  for _ in $(seq 150); do
    [ -S "$XDG_RUNTIME_DIR/dive-0" ] && gdbus call --session -d org.gnome.Mutter.RemoteDesktop -o /org/gnome/Mutter/RemoteDesktop -m org.freedesktop.DBus.Peer.Ping >/dev/null 2>&1 && break
    sleep 0.1
  done
  export WAYLAND_DISPLAY=dive-0 DISPLAY=$(sed -n "s/.*Using public X11 display \(:[0-9]*\).*/\1/p" "$DIVE_SHELL_LOG" | head -1)
  export XAUTHORITY=$(ls "$XDG_RUNTIME_DIR"/.mutter-Xwaylandauth.* 2>/dev/null | head -1)
  dbus-update-activation-environment WAYLAND_DISPLAY DISPLAY XAUTHORITY 2>/dev/null
  if [ -n "${SCALE:-}" ]; then gdctl set --layout-mode logical --logical-monitor --primary --monitor Meta-0 --scale "$SCALE" >&2
    # The part of GNOME that tells programs which go through XWayland, as our own windows do; without it they are drawn at twice their size.
    /usr/libexec/gsd-xsettings >/dev/null 2>&1 & p8=$!
    for _ in $(seq 50); do xrdb -query 2>/dev/null | grep -q "Xft.dpi" && break; sleep 0.1; done; fi
  # GNOME logs in with its overview open, sometimes a moment after it is up; go on once it has stayed closed.
  overview() { gdbus call --session -d org.gnome.Shell -o /org/gnome/Shell -m org.freedesktop.DBus.Properties."$@" 2>/dev/null; }
  closed=0
  for _ in $(seq 60); do
    case "$(overview Get org.gnome.Shell OverviewActive)" in
      *false*) closed=$((closed + 1)); [ "$closed" -ge 5 ] && break ;;
      *) closed=0; overview Set org.gnome.Shell OverviewActive "<false>" >/dev/null ;;
    esac
    sleep 0.1
  done
  # Our extension comes up a little later than the shell itself.
  if [ -n "$DIVE_UUID" ]; then gdbus wait --session --timeout 5 org.computerdive.Shell 2>/dev/null; fi
  sleep 0.4
  "$@"; rc=$?
  # GNOME first and at once: when it closes down by itself, or loses its sound server, its volume control crashes.
  kill -9 $p3 2>/dev/null; wait $p3 2>/dev/null; kill $p5 $p4 $p6 $p2 $p1 2>/dev/null; exit $rc
' headless "$@" 2> >(grep --line-buffered -vE "^dbus-daemon|^goa-daemon|libgoaidentity|xdg-desktop-portal|^$" >&2)
