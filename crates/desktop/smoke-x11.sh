#!/usr/bin/env bash
# SPDX-License-Identifier: GPL-3.0-or-later
set -euo pipefail

# Run inside a fresh 1080x720 Xvfb screen. The drag fixture has its first
# handle at (513,445); the post-release move deliberately checks event ordering.
if [ "$#" -ne 2 ] || [ -z "${DISPLAY:-}" ]; then
  echo 'Usage: xvfb-run -a -s "-screen 0 1080x720x24" bash crates/desktop/smoke-x11.sh ORDINARY SOLID' >&2
  exit 2
fi
D=$(mktemp -d artifacts/desktop-demo.XXXXXXXX)
ORD=$(realpath "$1")
SOL=$(realpath "$2")
printf 'desktop-smoke: artifacts=%s\n' "$D"
snap() {
  ffmpeg -y -loglevel error -f x11grab -video_size 1080x720 -i "$DISPLAY" -frames:v 1 -threads 1 "$D/$1.png"
}
path_dialog() {
  xdotool key "ctrl+$1"; sleep 0.3; xdotool key ctrl+a;
  xdotool type --clearmodifiers "$2"; xdotool key Return; sleep 0.5;
}
drag() {
  xdotool mousemove 513 445 mousedown 1; sleep 0.15;
  xdotool mousemove 560 460; sleep 0.18;
  xdotool mousemove 620 490; sleep 0.15;
  xdotool mouseup 1 mousemove 900 600;
}
target/debug/rwildfire-desktop "$ORD" >"$D/gui.log" 2>&1 & app=$!
trap 'kill "$app" 2>/dev/null || true' EXIT
timeout 10 xdotool search --sync --onlyvisible --pid "$app" --name '^RWildfire Desktop$' windowfocus %@
xdotool mousemove 900 600
sleep 5
snap ordinary-before
drag
sleep 5
snap ordinary-after
path_dialog s "$D/ordinary-edited.flame"
test -s "$D/ordinary-edited.flame"
xdotool key ctrl+z
sleep 5
snap ordinary-undo
path_dialog s "$D/ordinary-undo.flame"
cmp "$ORD" "$D/ordinary-undo.flame"
path_dialog o "$SOL"
sleep 4
snap solid-before
drag
sleep 4
snap solid-after
path_dialog s "$D/solid-edited.flame"
test -s "$D/solid-edited.flame"
xdotool key ctrl+z
sleep 4
snap solid-undo
path_dialog s "$D/solid-undo.flame"
cmp "$SOL" "$D/solid-undo.flame"
python3 - "$D" "$ORD" "$SOL" <<'PY'
import re, subprocess, sys
from pathlib import Path
work, *originals = map(Path, sys.argv[1:])
for name, original in zip(('ordinary','solid'), originals):
    before = original.read_bytes()
    after = (work / f'{name}-edited.flame').read_bytes()
    marker = re.search(rb'(<xform [^>]+? coefs="[^" ]+ [^" ]+ [^" ]+ [^" ]+ )([^" ]+) ([^" ]+)"', before)
    changed = re.search(rb'(<xform [^>]+? coefs="[^" ]+ [^" ]+ [^" ]+ [^" ]+ )([^" ]+) ([^" ]+)"', after)
    x, y = map(float, changed.groups()[1:])
    assert -0.14 < x < -0.11 and -0.39 < y < -0.35, (name, x, y)
    assert after[:changed.start(2)] == before[:marker.start(2)] and after[changed.end():] == before[marker.end():], name
    def canvas_pixels(stage):
        frame = work / f'{name}-{stage}.png'
        return subprocess.check_output(['ffmpeg', '-loglevel', 'error', '-i', str(frame), '-vf',
            'crop=280:360:745:95', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-threads', '1', '-'])
    start, edited, undo = map(canvas_pixels, ('before', 'after', 'undo'))
    assert len(start) == len(edited) == len(undo) == 280 * 360 * 3, name
    assert sum(a != b for a, b in zip(start, edited)) > 3000, (name, 'render did not change')
    assert start == undo, (name, 'undo did not restore original preview pixels')
    (work / f'{name}-coordinates.txt').write_text(f'{x} {y}\n')
    print(f'{name}: pointer drag changed preview and saved only X/Y ({x}, {y}); undo byte-identical')
PY
