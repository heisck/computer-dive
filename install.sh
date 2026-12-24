#!/bin/sh
# Installs Computer Dive for you alone, on Linux with GNOME; no part of it needs root but missing system packages.
#   curl -fsSL https://raw.githubusercontent.com/heisck/computer-dive/main/install.sh | sh
#   ./install.sh --source         build it from this checkout instead (needs Rust)
# Also: --no-voice (typing only)  --no-shortcut  --no-extension  --version v0.1.0  --uninstall
set -eu
repo=heisck/computer-dive
app=${DIVE_APP:-${HOME:?}/.local/lib/computer-dive}
app=${app%/}
bin=$HOME/.local/bin
share=${XDG_DATA_HOME:-$HOME/.local/share}
id=org.computerdive.Dive
uuid=computer-dive@computerdive.org
# All of it is read before any of it runs: a download that breaks off does nothing, and what is started here can't read the rest of it.
main() {
source='' voice=1 shortcut=1 extension=1 version='' uninstall=''
while [ $# -gt 0 ]; do
  case $1 in
    --source) source=1 ;; --no-voice) voice='' ;; --no-shortcut) shortcut='' ;; --no-extension) extension='' ;; --uninstall) uninstall=1 ;;
    --version) version=${2:?--version needs a tag, such as v0.1.0}; shift ;;
    *) sed -n '2,5s/^# \{0,1\}//p' "$0" 2>/dev/null; exit 2 ;;
  esac
  shift
done
say() { printf '\033[1m%s\033[0m\n' "$*"; }
die() { printf 'install: %s\n' "$*" >&2; exit 1; }
[ "$(uname -s)" = Linux ] || die "only Linux with GNOME works so far"
[ "$(id -u)" != 0 ] || die "run it as yourself, not as root"
case $app in /*/*) ;; *) die "DIVE_APP has to be a full path" ;; esac

# Adds to, or takes from, the two lists GNOME keeps (extensions, custom shortcuts), leaving everything else in them alone.
gnome() {
  /usr/bin/python3 - "$@" <<'PY'
import sys
from gi.repository import Gio
what, how, extra = sys.argv[1], sys.argv[2], sys.argv[3:]
known = Gio.SettingsSchemaSource.get_default()
schema, key = {"extension": ("org.gnome.shell", "enabled-extensions"), "shortcut": ("org.gnome.settings-daemon.plugins.media-keys", "custom-keybindings")}[what]
if not known or not known.lookup(schema, True): sys.exit("GNOME's settings aren't here")
s = Gio.Settings.new(schema); had = list(s.get_strv(key))
item = extra[0] if what == "extension" else "/org/gnome/settings-daemon/plugins/media-keys/custom-keybindings/computer-dive/"
if what == "shortcut":
    of = lambda path: Gio.Settings.new_with_path(schema + ".custom-keybinding", path)
    own = of(item)
    if how == "add":
        binding, command = extra
        binding = own.get_string("binding") or binding  # they may have moved it to another key
        def used():
            for n in ["org.gnome.desktop.wm.keybindings", "org.gnome.shell.keybindings", "org.gnome.mutter.keybindings", schema]:
                about = known.lookup(n, True)
                if not about: continue
                o = Gio.Settings.new(n)
                for v in map(o.get_value, about.list_keys()):
                    if v.get_type_string() == "as" and binding.lower() in [b.lower() for b in v.unpack()]: return True
            return any(of(p).get_string("binding").lower() == binding.lower() for p in had if p != item)
        if used(): sys.exit("that shortcut is taken")
        for k, v in [("name", "Computer Dive"), ("command", command), ("binding", binding)]: own.set_string(k, v)
    else:
        for k in ("name", "command", "binding"): own.reset(k)
now = [x for x in had if x != item] if how == "remove" else had if item in had else had + [item]
if now != had: s.set_strv(key, now)
Gio.Settings.sync()
PY
}

if [ -n "$uninstall" ]; then
  if [ -x "$app/dive" ]; then
    "$app/dive" quit >/dev/null 2>&1 || true
    rm -rf -- "${app:?}"
  fi
  gnome shortcut remove 2>/dev/null || true
  gnome extension remove "$uuid" 2>/dev/null || true
  [ "$(readlink "$bin/dive")" != "$app/dive" ] || rm -f -- "${bin:?}/dive"
  rm -f -- "${share:?}/applications/${id:?}.desktop" "${share:?}/icons/hicolor/scalable/apps/${id:?}.svg"
  rm -rf -- "${share:?}/gnome-shell/extensions/${uuid:?}"
  say "Computer Dive is gone. What it learned and your settings are still in $share/computer-dive and ~/.config/computer-dive, its logs and any sound you had it keep in ${XDG_STATE_HOME:-$HOME/.local/state}/computer-dive."
  exit 0
fi

# What the system has to have.
lacks() {
  /usr/bin/python3 - 2>/dev/null <<'PY' || echo python
import importlib
try:
    import gi, cairo
    for n, v in [("Gtk", "3.0"), ("WebKit2", "4.1"), ("Gst", "1.0"), ("GstApp", "1.0")]:
        gi.require_version(n, v); importlib.import_module("gi.repository." + n)
    from gi.repository import Gst
    Gst.init(None)
    if not Gst.ElementFactory.find("pipewiresrc"): print("pipewiresrc")
except Exception as e: print("python:", e)
PY
  command -v parec >/dev/null || command -v pw-record >/dev/null || echo recorder
}
missing=$(lacks)
if [ -n "$missing" ]; then
  if command -v dnf >/dev/null; then get="dnf install -y python3-gobject python3-cairo gtk3 webkit2gtk4.1 gstreamer1-plugins-base pipewire-gstreamer pulseaudio-utils"
  elif command -v apt-get >/dev/null; then get="apt-get install -y python3-gi python3-gi-cairo gir1.2-gtk-3.0 gir1.2-webkit2-4.1 gir1.2-gst-plugins-base-1.0 gstreamer1.0-pipewire pulseaudio-utils"
  elif command -v pacman >/dev/null; then get="pacman -S --needed --noconfirm python-gobject python-cairo gtk3 webkit2gtk-4.1 gst-plugins-base gst-plugin-pipewire libpulse"
  else die "missing: $missing. It needs PyGObject, GTK 3, WebKitGTK 4.1, GStreamer with its PipeWire plugin, and parec"; fi
  say "Some system packages are missing. This gets them:"
  echo "  sudo $get"
  # shellcheck disable=SC2086
  sudo $get || die "run that command, then this again"
  missing=$(lacks)
  [ -z "$missing" ] || die "still missing after that: $missing. /usr/bin/python3 has to be the system's own ($(/usr/bin/python3 --version 2>&1))"
fi

new=$app.new
rm -rf -- "${new:?}"; mkdir -p "$new" "$bin"
trap 'rm -rf -- "${new:?}"' EXIT
if [ -n "$source" ]; then
  here=$(cd "$(dirname "$0")" && pwd)
  [ -f "$here/core/Cargo.toml" ] || die "--source has to be run from a checkout"
  PATH=$PATH:$HOME/.cargo/bin
  command -v cargo >/dev/null || die "--source needs Rust: https://rustup.rs"
  say "Building"
  (cd "$here/core" && cargo build --release --locked)
  "$here/scripts/package.sh" "$new"
else
  case $(uname -m) in x86_64) arch=x86_64 ;; aarch64|arm64) arch=aarch64 ;; *) die "no build for $(uname -m); try --source" ;; esac
  file=computer-dive-linux-$arch.tar.gz
  from=https://github.com/$repo/releases/latest/download
  [ -z "$version" ] || from=https://github.com/$repo/releases/download/$version
  say "Downloading $file"
  curl -fL --progress-bar -o "$new/$file" "$from/$file" || die "$from/$file can't be had"
  curl -fsSL -o "$new/$file.sha256" "$from/$file.sha256" || die "its checksum can't be had"
  (cd "$new" && sha256sum -c --quiet "$file.sha256") || die "the download is damaged"
  tar -xzf "$new/$file" -C "$new" --strip-components=1
  rm -f -- "${new:?}/${file:?}" "${new:?}/${file:?}.sha256"
fi
"$new/dive" version >/dev/null || die "the program doesn't run here; try --source"

# The new one takes the old one's place; the speech part, which is large, moves over.
link=1
if [ -e "$bin/dive" ] || [ -L "$bin/dive" ]; then
  [ "$(readlink "$bin/dive")" = "$app/dive" ] || { link=''; echo "$bin/dive is another program and stays; this one is $app/dive."; }
fi
ran=''
if [ -e "$app" ]; then
  [ -x "$app/dive" ] || die "$app is something else; set DIVE_APP to another folder"
  # The one that is running can't go on without its files.
  if "$app/dive" quit >/dev/null 2>&1; then ran=1; sleep 2; fi
  [ ! -d "$app/stt" ] || mv "$app/stt" "$new/stt"
  rm -rf -- "${app:?}"
fi
mv "$new" "$app"
[ -z "$link" ] || ln -sfn "$app/dive" "$bin/dive"

if [ -n "$voice" ]; then
  say "Setting up speech, which runs on this computer (about 1.1 GB the first time, 1.2 GB more without a graphics chip)"
  PATH=$PATH:$HOME/.local/bin:$HOME/.cargo/bin:$app/stt/uv
  mkdir -p "$app/stt"
  if ! command -v uv >/dev/null; then
    curl -LsSf https://astral.sh/uv/install.sh | env UV_UNMANAGED_INSTALL="$app/stt/uv" sh >/dev/null
  fi
  py=$app/stt/.venv/bin/python
  [ -x "$py" ] || uv venv -q --python 3.12 "$app/stt/.venv"
  grep -Ev '^(pytest|soundfile)' "$app/voice/requirements.txt" | uv pip install -q --python "$py" --torch-backend cpu -r -
  # 3: no graphics chip, or a slow one. Then the other model is the quicker one.
  "$py" "$app/voice/dive_stt.py" 2>/dev/null || { [ $? = 3 ] && uv pip install -q --python "$py" --torch-backend cpu -r "$app/voice/requirements-cpu.txt" && "$py" "$app/voice/dive_stt.py"; } ||
    die "the speech model doesn't start; try again, or --no-voice"
  # Only for when it is asked to talk, so nothing else waits for it.
  "$py" "$app/voice/dive_speak.py" --fetch || echo "It can't talk yet, only write. For that: $py $app/voice/dive_speak.py --fetch"
fi

mkdir -p "$share/applications" "$share/icons/hicolor/scalable/apps"
cp "$app/ui/web/icon.svg" "$share/icons/hicolor/scalable/apps/$id.svg"
cat >"$share/applications/$id.desktop" <<EOF
[Desktop Entry]
Type=Application
Name=Computer Dive
Comment=Say what you want done on this computer
Exec="$app/dive" open
Icon=$id
Terminal=false
StartupNotify=false
Categories=Utility;Accessibility;
Keywords=voice;assistant;agent;speech;
Actions=quit;

[Desktop Action quit]
Name=Quit
Exec="$app/dive" quit
EOF
if command -v update-desktop-database >/dev/null; then update-desktop-database -q "$share/applications" 2>/dev/null || true; fi
opens=''
if [ -n "$shortcut" ]; then
  if gnome shortcut add '<Super><Alt>d' "\"$app/dive\" open"; then opens="its shortcut (Super+Alt+D unless you changed it), "; else echo "No shortcut was set."; fi
fi
relog=''
if [ -n "$extension" ]; then
  to=$share/gnome-shell/extensions/$uuid
  if ! diff -rq "$app/shell-extension" "$to" >/dev/null 2>&1; then
    relog=1; rm -rf -- "${to:?}"; mkdir -p "$(dirname "$to")"; cp -r "$app/shell-extension" "$to"
  fi
  gnome extension add "$uuid" || echo "Turn on the extension \"Computer Dive\" in GNOME's Extensions app."
fi

say "Computer Dive $("$app/dive" version | cut -d' ' -f2) is installed."
echo "Open it with ${opens}its icon among your apps, or \`dive open\`."
[ -z "$relog" ] || echo "Log out and in once first, so that GNOME loads its extension."
command -v claude >/dev/null || command -v codex >/dev/null || command -v agy >/dev/null || echo "It works through an AI you have: install and sign in to Claude Code, Codex or Antigravity (\`dive models\` shows what it finds)."
case ":$PATH:" in *":$bin:"*) ;; *) echo "$bin isn't in your PATH, so in a terminal write $bin/dive." ;; esac
[ -z "$ran" ] || { "$app/dive" open && echo "It was running, so it is open again."; }
}
main "$@" </dev/null
