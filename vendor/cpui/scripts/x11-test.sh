#!/bin/sh
# Drives the hello example in a real X11 window on a virtual Linux screen:
#   scripts/x11-test.sh            # screenshots go to target/tmp/x11-test/
# Needs Xvfb, openbox, xdotool, xclip, ImageMagick (import, convert), dbus (dbus-run-session),
# python3-dbus and python3-gi. Checks presenting, input, clipboard, resizing, no idle frames and
# the portal's appearance.
set -eu
cd "$(dirname "$0")/.."
out=target/tmp/x11-test
mkdir -p "$out"
cargo build --release -p cpui --example hello
hello=${CARGO_TARGET_DIR:-target}/release/examples/hello

Xvfb :99 -screen 0 1000x700x24 >/dev/null 2>&1 &
xvfb=$!
export DISPLAY=:99
sleep 1
openbox >/dev/null 2>&1 &
sleep 0.5
trap 'kill $xvfb 2>/dev/null || true' EXIT

fail() {
    echo "FAILED: $1" >&2
    exit 1
}
# Brightness (0–255) of the screen pixel at ($1, $2).
luma() {
    import -window root png:- | convert png:- -crop "1x1+$1+$2" -colorspace Gray -format '%[fx:int(255*u)]' info:
}

# The window is at (101, 77); coordinates below are screen coordinates.
CPUI_TRACE=1 "$hello" 2>"$out/trace.log" &
app=$!
sleep 2
xdotool search --name "Hello CPUI" >/dev/null || fail "the window did not appear"
grep -q "first frame drawn" "$out/trace.log" || fail "no frame was drawn"
xdotool mousemove 158 162 click 1
sleep 0.3
xdotool mousemove 400 208 click 1
sleep 0.3
xdotool type --delay 30 "hello linux"
xdotool key Return
sleep 0.3
xdotool key ctrl+a
sleep 0.2
xdotool key ctrl+c
sleep 0.5
copied=$(timeout 3 xclip -o -selection clipboard)
[ "$copied" = "hello linux" ] || fail "typed and copied text is '$copied'"
printf ' pasted 粘贴' | xclip -i -selection clipboard
sleep 0.3
xdotool key End
sleep 0.2
xdotool key ctrl+v
sleep 0.5
xdotool key ctrl+a
sleep 0.2
xdotool key ctrl+c
sleep 0.5
copied=$(timeout 3 xclip -o -selection clipboard)
[ "$copied" = "hello linux pasted 粘贴" ] || fail "text after pasting is '$copied'"
import -window root "$out/input.png"
xdotool windowsize "$(xdotool search --name "Hello CPUI" | head -1)" 520 320
sleep 0.8
import -window root "$out/resized.png"
[ "$(luma 700 500)" -lt 40 ] || fail "the window did not shrink"
before=$(grep -c "frame drawn" "$out/trace.log")
sleep 3
after=$(grep -c "frame drawn" "$out/trace.log")
[ "$before" = "$after" ] || fail "$((after - before)) frames were drawn while idle"
kill $app

# The mock portal reports dark, then light 1.5 s after the first read.
cat >"$out/appearance.sh" <<EOS
python3 scripts/mock_portal.py &
portal=\$!
sleep 1
"$hello" &
app=\$!
sleep 1.2
import -window root "$out/dark.png"
sleep 2.5
import -window root "$out/light.png"
kill \$app \$portal
EOS
dbus-run-session -- sh "$out/appearance.sh"
dark=$(convert "$out/dark.png" -crop 1x1+500+400 -colorspace Gray -format '%[fx:int(255*u)]' info:)
light=$(convert "$out/light.png" -crop 1x1+500+400 -colorspace Gray -format '%[fx:int(255*u)]' info:)
[ "$dark" -lt 60 ] || fail "the window is not dark while the portal reports dark ($dark)"
[ "$light" -gt 200 ] || fail "the window did not turn light with the portal ($light)"
echo "x11 test passed; screenshots in $out"
