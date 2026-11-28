#!/bin/bash
# shellcheck disable=SC2015,SC2016  # "a && ok || bad" is intended; mocks are single-quoted on purpose
#
# Tests for cf31fix.sh and brightnessctl.sh without the real hardware: zenity,
# amixer, xinput, xinput_calibrator, xrandr, systemctl and sleep are replaced
# by mocks that log their calls. Run as a normal user (needs bash, bc, sed, awk).
#
#   ./tests/test.sh
#
set -u

repo="$(readlink -f "$(dirname "$0")/..")"
work="$(mktemp -d)" || { echo "cannot create temporary directory" >&2; exit 2; }
trap 'rm -rf "$work"' EXIT

pass=0
fail=0
ok()  { pass=$((pass + 1)); echo "ok   $*"; }
bad() { fail=$((fail + 1)); echo "FAIL $*"; }

[ "$(id -u)" -ne 0 ] || { echo "run as a normal user"; exit 2; }
command -v bc > /dev/null || { echo "missing: bc"; exit 2; }

mock="$work/mock"
log="$work/calls.log"
mkdir -p "$mock"
mk() { printf '#!/bin/bash\n%s\n' "$2" > "$mock/$1"; chmod +x "$mock/$1"; }

mk zenity 'echo "zenity $*" >> "$LOG"; [ -n "${ZENITY_OUT:-}" ] && echo "$ZENITY_OUT"; exit "${ZENITY_RC:-0}"'
# amixer: "set ... mute" is remembered in $STATE_FILE (also written by the
# systemctl mock, see below), otherwise the state comes from AMIXER_STATE
mk amixer 'echo "amixer $*" >> "$LOG"
[[ " $* " == *" mute "* ]] && echo off > "$STATE_FILE"
if [[ " $* " == *" get "* ]]; then
	st=$(cat "$STATE_FILE" 2> /dev/null) || st="${AMIXER_STATE:-on}"
	echo "Simple mixer control '"'"'Headphone'"'"',0"
	echo "  Front Left: Playback 40 [${AMIXER_PCT:-100}%] [-10.00dB] [$st]"
	echo "  Front Right: Playback 40 [${AMIXER_PCT:-100}%] [-10.00dB] [$st]"
fi'
mk xinput 'echo "xinput $*" >> "$LOG"
case "$1" in
	list) [ -n "${NO_TOUCH:-}" ] || echo "Fujitsu Component USB Touch Panel"
		# many devices after the panel: a reader that stops early (grep -q)
		# would make this writer die of SIGPIPE, which pipefail reports
		for i in $(seq 1 2000); do echo "Virtual input device $i"; done ;;
	list-props) echo "	libinput Calibration Matrix (290):	1.100000, 0.000000, -0.050000, 0.000000, 1.200000, -0.100000, 0.000000, 0.000000, 1.000000" ;;
esac'
mk xinput_calibrator 'echo "xinput_calibrator $*" >> "$LOG"; cat "$CALIB_OUT"; exit "${CALIB_RC:-0}"'
mk xrandr 'echo "Screen 0: minimum 8 x 8, current 1024 x 768"; echo "LVDS1 connected primary 1024x768+0+0"; echo "   1024x768      60.00*+"; echo "VGA1 connected 1280x1024+1024+0"; echo "   1280x1024     60.02*+"'
# systemctl: PipeWire counts as running with PW_ACTIVE_RC=0. With
# PW_READS_OVERRIDE set, a restart behaves like PipeWire honouring the
# override: it switches Headphone on if the override says so.
mk systemctl 'echo "systemctl $*" >> "$LOG"
case " $* " in
	*" is-active "*) exit "${PW_ACTIVE_RC:-3}" ;;
	*" try-restart "*)
		if [ -n "${PW_READS_OVERRIDE:-}" ] && grep -qx "switch = on" "$HOME/.config/alsa-card-profile/mixer/paths/analog-output-speaker.conf" 2> /dev/null; then
			echo on > "$STATE_FILE"
		fi ;;
esac
exit 0'
mk sleep 'echo "sleep $*" >> "$LOG"; [ -n "${SLEEP_KILLS_PARENT:-}" ] && kill -TERM "$PPID"; exit 0'

export TMPDIR="$work/tmp"
mkdir -p "$TMPDIR"
export LOG="$log" PATH="$mock:$PATH" DISPLAY=":0" XDG_SESSION_TYPE="x11"
export STATE_FILE="$work/amixer-state"
unset XDG_CONFIG_HOME

# Fake PipeWire profile, found via XDG_DATA_DIRS (first entry has none)
acp_src="$work/share/alsa-card-profile/mixer/paths/analog-output-speaker.conf"
mkdir -p "$(dirname "$acp_src")"
cat > "$acp_src" <<'EOF'
[General]
description-key = analog-output-speaker

[Element Master]
switch = mute
volume = merge

[Element Headphone]
switch = off
volume = off

[Element Headphone,1]
switch = off
volume = off
EOF
export XDG_DATA_DIRS="$work/empty:$work/share"

calib_ok="$work/calib-ok.txt"
cat > "$calib_ok" <<'EOF'
Calibrating EVDEV driver for "Fujitsu Component USB Touch Panel" id=11
DEBUG: Adding click 0 (X=500, Y=400)
DEBUG: Mis-click detected, click 1 (X=900, Y=410) not aligned with click 0 (X=500, Y=400) or click 3 (X=0, Y=0) (threshold=15)
DEBUG: Adding click 0 (X=153, Y=110)
DEBUG: Adding click 1 (X=868, Y=112)
DEBUG: Adding click 2 (X=151, Y=655)
DEBUG: Adding click 3 (X=870, Y=657)
EOF
export CALIB_OUT="$calib_ok"

newhome() {
	export HOME="$work/home$1"
	rm -rf "$HOME" "$log" "$STATE_FILE"
	mkdir -p "$HOME"
	: > "$log"
	ovr="$HOME/.config/alsa-card-profile/mixer/paths/analog-output-speaker.conf"
}
fix() { bash "$repo/cf31fix.sh" "$@"; }

# Expected matrix with the formulas of the original script (scale=5, %f)
exp_calc() { echo "scale=5; $1" | bc -l | awk '{printf "%f", $0}'; }
ea=$(exp_calc "(1024 * 6 / 8) / (870 - 153)")
ec=$(exp_calc "((1024 / 8) - ($ea * 153)) / 1024")
ee=$(exp_calc "(768 * 6 / 8) / (657 - 110)")
ef=$(exp_calc "((768 / 8) - ($ee * 110)) / 768")
expected="$ea 0 $ec 0 $ee $ef 0 0 1"

# 1: missing xinput_calibrator -> abort before writing anything (issue #1)
# (isolated PATH: only the mocks without xinput_calibrator, plus id)
newhome 1
iso="$work/iso"
mkdir -p "$iso"
for t in "$mock"/*; do [ "${t##*/}" = xinput_calibrator ] || ln -sf "$t" "$iso/"; done
ln -sf "$(command -v id)" "$iso/id"
bash_bin="$(command -v bash)"
out="$(PATH="$iso" "$bash_bin" "$repo/cf31fix.sh" -c 2>&1)"; rc=$?
if [ $rc -eq 1 ] && [[ $out == *"xinput_calibrator (package: xinput-calibrator"* ]] && [ -z "$(find "$HOME" -mindepth 1 -print -quit)" ] && ! grep -q set-prop "$log"; then
	ok "missing xinput_calibrator: abort, nothing written, touchscreen untouched"
else bad "missing tool (rc=$rc, out=$out, files=$(find "$HOME" -mindepth 1))"; fi

# 2: audio fix without ~/.config/systemd/user (issue #1)
newhome 2
out="$(fix -a 2>&1)"; rc=$?
svc="$HOME/.config/systemd/user/audiofix.service"
if [ $rc -eq 0 ] && [ -f "$svc" ] && [ -x "$HOME/.config/audiofix.sh" ] && grep -q '^ExecStart=%h/.config/audiofix.sh$' "$svc" \
	&& grep -qx 'systemctl --user daemon-reload' "$log" && grep -qx 'systemctl --user enable --now audiofix.service' "$log"; then
	ok "audio fix creates the systemd dir, reloads and enables"
else bad "audio fix (rc=$rc, out=$out, log=$(cat "$log"))"; fi
bash -n "$HOME/.config/audiofix.sh" && ok "generated audiofix.sh is valid bash" || bad "audiofix.sh syntax"

# 3: generated audiofix.sh unmutes / sets 100%, and leaves a good state alone
: > "$log"
( AMIXER_STATE=off SLEEP_KILLS_PARENT=1 bash "$HOME/.config/audiofix.sh" ) 2> /dev/null
a1=$(grep -c 'set Headphone,0 100%,100% on' "$log")
: > "$log"
( AMIXER_PCT=60 SLEEP_KILLS_PARENT=1 bash "$HOME/.config/audiofix.sh" ) 2> /dev/null
a2=$(grep -c 'set Headphone,0 100%,100% on' "$log")
: > "$log"
( SLEEP_KILLS_PARENT=1 bash "$HOME/.config/audiofix.sh" ) 2> /dev/null
a3=$(grep -c 'set Headphone,0 100%,100% on' "$log")
[ "$a1$a2$a3" = 110 ] && ok "audiofix.sh: muted -> set, 60% -> set, 100% on -> untouched" || bad "audiofix.sh ($a1 $a2 $a3)"

# 4: touchscreen calibration: matrix like the original formulas, last click 0 counts
newhome 4
mkdir -p "$HOME/.config/systemd/user"
echo "[Unit]" > "$HOME/.config/systemd/user/touchscreenfix.service"
out="$(fix -c 2>&1)"; rc=$?
gen="$HOME/.config/touchscreenfix.sh"
desk="$HOME/.config/autostart/cf31-touchscreenfix.desktop"
last_set=$(grep 'xinput set-prop' "$log" | tail -n 1)
if [ $rc -eq 0 ] && [ "$last_set" = "xinput set-prop Fujitsu Component USB Touch Panel libinput Calibration Matrix $expected" ]; then
	ok "matrix applied: $expected"
else bad "matrix (rc=$rc, out=$out, last=$last_set, expected=$expected)"; fi
if [ -x "$gen" ] && grep -qF "$expected" "$gen" && grep -qx "Exec=\"$HOME/.config/touchscreenfix.sh\"" "$desk"; then
	ok "touchscreenfix.sh + autostart entry with absolute path"
else bad "generated files ($(ls -R "$HOME/.config"))"; fi
if [ ! -e "$HOME/.config/systemd/user/touchscreenfix.service" ] && grep -qx 'systemctl --user disable touchscreenfix.service' "$log"; then
	ok "old touchscreenfix.service disabled and removed"
else bad "old service ($(cat "$log"))"; fi
[ -z "$(find "$TMPDIR" -mindepth 1 -print -quit)" ] && ok "temporary calibration file removed" || bad "temp file left: $(ls "$TMPDIR")"

# 5: generated touchscreenfix.sh waits for the device and applies three times
: > "$log"
bash "$gen"; rc=$?
n=$(grep -c "set-prop Fujitsu Component USB Touch Panel libinput Calibration Matrix $expected" "$log")
[ $rc -eq 0 ] && [ "$n" = 3 ] && ok "touchscreenfix.sh applies the matrix 3 times" || bad "touchscreenfix.sh (rc=$rc, n=$n)"
: > "$log"
NO_TOUCH=1 bash "$gen" 2> /dev/null; rc=$?
[ $rc -eq 1 ] && [ "$(grep -c '^sleep 2$' "$log")" = 60 ] && ! grep -q set-prop "$log" && ok "touchscreenfix.sh gives up after 60 tries without device" || bad "touchscreenfix.sh no device (rc=$rc)"

# 6: cancelled calibration -> old matrix restored, nothing written
newhome 6
out="$(CALIB_RC=1 fix -c 2>&1)"; rc=$?
last_set=$(grep 'xinput set-prop' "$log" | tail -n 1)
if [ $rc -eq 1 ] && [[ $last_set == *"Matrix 1.100000 0.000000 -0.050000 0.000000 1.200000 -0.100000 0.000000 0.000000 1.000000" ]] && [ ! -e "$HOME/.config/touchscreenfix.sh" ]; then
	ok "cancelled calibration restores the old matrix"
else bad "cancel (rc=$rc, out=$out, last=$last_set)"; fi

# 7: incomplete calibration output -> abort + restore
newhome 7
head -n 3 "$calib_ok" > "$work/calib-short.txt"
out="$(CALIB_OUT="$work/calib-short.txt" fix -c 2>&1)"; rc=$?
last_set=$(grep 'xinput set-prop' "$log" | tail -n 1)
[ $rc -eq 1 ] && [[ $out == *"incomplete"* ]] && [[ $last_set == *"1.100000"* ]] && ok "incomplete calibration: abort + restore" || bad "incomplete (rc=$rc, out=$out)"

# 8: wayland, no touch device, root
newhome 8
out="$(XDG_SESSION_TYPE=wayland fix -c 2>&1)"; rc=$?
[ $rc -eq 1 ] && [[ $out == *Wayland* ]] && ok "wayland refused" || bad "wayland (rc=$rc, out=$out)"
out="$(NO_TOUCH=1 fix -c 2>&1)"; rc=$?
[ $rc -eq 1 ] && [[ $out == *"not found"* ]] && ok "missing touch panel refused" || bad "no touch (rc=$rc, out=$out)"

# 9: GUI: Touchscreen button chosen; errors are shown with zenity --error
newhome 9
out="$(ZENITY_RC=1 ZENITY_OUT=Touchscreen NO_TOUCH=1 fix 2>&1)"; rc=$?
[ $rc -eq 1 ] && grep -q '^zenity --error' "$log" && ok "GUI: Touchscreen button, error dialog" || bad "GUI (rc=$rc, log=$(cat "$log"))"
newhome 9b
out="$(ZENITY_RC=5 fix 2>&1)"; rc=$?
[ $rc -eq 0 ] && [ -z "$(find "$HOME" -mindepth 1 -print -quit)" ] && ok "GUI: dialog closed -> nothing done" || bad "GUI closed (rc=$rc)"

# 9c: home path with a space and a percent sign -> Exec= quoted and escaped
export HOME="$work/my home 100%"
rm -rf "$HOME"; mkdir -p "$HOME"; : > "$log"
out="$(fix -c 2>&1)"; rc=$?
[ $rc -eq 0 ] && grep -qxF "Exec=\"$work/my home 100%%/.config/touchscreenfix.sh\"" "$HOME/.config/autostart/cf31-touchscreenfix.desktop" && ok "Exec= with space and % escaped" || bad "Exec escaping (rc=$rc, $(grep Exec "$HOME/.config/autostart/cf31-touchscreenfix.desktop" 2>&1))"

# 9d: applying the new matrix fails -> old matrix restored, nothing saved
newhome 9d
mk xinput 'echo "xinput $*" >> "$LOG"
case "$1" in
	list) echo "Fujitsu Component USB Touch Panel" ;;
	list-props) echo "	libinput Calibration Matrix (290):	1.100000, 0.000000, -0.050000, 0.000000, 1.200000, -0.100000, 0.000000, 0.000000, 1.000000" ;;
	set-prop) [[ "$*" == *" 1.071120 "* ]] && exit 1 ;;
esac'
out="$(fix -c 2>&1)"; rc=$?
last_set=$(grep 'xinput set-prop' "$log" | tail -n 1)
[ $rc -ne 0 ] && [[ $last_set == *"1.100000"* ]] && [ ! -e "$HOME/.config/touchscreenfix.sh" ] && ok "failing set-prop: restore, nothing saved" || bad "failing set-prop (rc=$rc, last=$last_set)"

# 9e: device without libinput calibration matrix -> abort before any change
newhome 9e
mk xinput 'echo "xinput $*" >> "$LOG"; [ "$1" = list ] && echo "Fujitsu Component USB Touch Panel"; exit 0'
out="$(fix -c 2>&1)"; rc=$?
[ $rc -eq 1 ] && ! grep -q set-prop "$log" && [[ $out == *libinput* ]] && ok "no libinput matrix: abort, untouched" || bad "no matrix (rc=$rc, out=$out)"

# 9f: PipeWire honours the override -> profile copy, old polling service removed
newhome 9f
mkdir -p "$HOME/.config/systemd/user"
echo "[Unit]" > "$HOME/.config/systemd/user/audiofix.service"
echo "#!/bin/bash" > "$HOME/.config/audiofix.sh"
out="$(PW_ACTIVE_RC=0 PW_READS_OVERRIDE=1 fix -a 2>&1)"; rc=$?
hp=$(awk '/^\[/ { s = $0 } s == "[Element Headphone]" && /=/' "$ovr" 2> /dev/null | tr '\n' ' ')
hp1=$(awk '/^\[/ { s = $0 } s == "[Element Headphone,1]" && /=/' "$ovr" 2> /dev/null | tr '\n' ' ')
if [ $rc -eq 0 ] && head -n 1 "$ovr" | grep -qF "# Generated by cf31fix.sh from $acp_src" \
	&& [ "$hp" = "switch = on volume = zero " ] && [ "$hp1" = "switch = off volume = off " ] \
	&& grep -qx 'volume = merge' "$ovr" && [ ! -e "$ovr.tmp" ]; then
	ok "PipeWire fix: only [Element Headphone] changed (on, 0 dB)"
else bad "PipeWire override (rc=$rc, out=$out, hp=$hp, hp1=$hp1)"; fi
if grep -qx 'amixer -q -c0 set Headphone mute' "$log" && grep -q '^systemctl --user try-restart pipewire.service' "$log" \
	&& grep -qx 'systemctl --user disable --now audiofix.service' "$log" && ! grep -q 'enable --now' "$log" \
	&& [ ! -e "$HOME/.config/systemd/user/audiofix.service" ] && [ ! -e "$HOME/.config/audiofix.sh" ]; then
	ok "PipeWire fix: tested by mute + restart, old audiofix.service removed"
else bad "PipeWire fix steps (log=$(cat "$log"))"; fi
out="$(PW_ACTIVE_RC=0 PW_READS_OVERRIDE=1 fix -a 2>&1)"; rc=$?
[ $rc -eq 0 ] && [ "$(grep -c 'switch = on' "$ovr")" = 1 ] && ok "PipeWire fix: running it again replaces its own file" || bad "rerun (rc=$rc, out=$out)"

# 9g: PipeWire ignores the override -> removed again, polling service instead
newhome 9g
out="$(PW_ACTIVE_RC=0 fix -a 2>&1)"; rc=$?
if [ $rc -eq 0 ] && [ ! -e "$ovr" ] && [ "$(grep -c '^sleep 0.5$' "$log")" = 20 ] \
	&& grep -qx 'systemctl --user enable --now audiofix.service' "$log" && [[ $out == *"did not use"* ]]; then
	ok "override not used: removed, falls back to audiofix.service"
else bad "fallback (rc=$rc, out=$out)"; fi

# 9h: foreign override, missing or unexpected profile -> untouched, fallback
newhome 9h
mkdir -p "$(dirname "$ovr")"
echo "my own" > "$ovr"
out="$(PW_ACTIVE_RC=0 PW_READS_OVERRIDE=1 fix -a 2>&1)"; rc=$?
[ $rc -eq 0 ] && [ "$(cat "$ovr")" = "my own" ] && grep -q 'enable --now audiofix.service' "$log" && ! grep -q ' mute$' "$log" \
	&& ok "foreign override left alone, fallback" || bad "foreign override (rc=$rc, out=$out)"
newhome 9i
out="$(XDG_DATA_DIRS="$work/empty" PW_ACTIVE_RC=0 fix -a 2>&1)"; rc=$?
[ $rc -eq 0 ] && [[ $out == *"not found"* ]] && grep -q 'enable --now audiofix.service' "$log" && ok "no PipeWire profile: fallback" || bad "no profile (rc=$rc, out=$out)"
newhome 9j
mkdir -p "$work/odd/alsa-card-profile/mixer/paths"
printf '[Element Master]\nswitch = mute\n' > "$work/odd/alsa-card-profile/mixer/paths/analog-output-speaker.conf"
out="$(XDG_DATA_DIRS="$work/odd" PW_ACTIVE_RC=0 fix -a 2>&1)"; rc=$?
[ $rc -eq 0 ] && [[ $out == *"Unexpected format"* ]] && [ -z "$(find "$HOME/.config/alsa-card-profile" -type f 2> /dev/null)" ] \
	&& grep -q 'enable --now audiofix.service' "$log" && ok "profile without Headphone section: nothing written, fallback" || bad "odd profile (rc=$rc, out=$out)"

# 10: help and wrong option
fix -h > /dev/null 2>&1 && ok "-h" || bad "-h"
fix -x > /dev/null 2>&1; [ $? -eq 1 ] && ok "invalid option -> 1" || bad "invalid option"

# 11-13: brightnessctl.sh with a fake backlight
bl="$work/backlight"
mkdir -p "$bl"
echo 1415 > "$bl/max_brightness"
b() { # prints the new brightness, or "ERR" if brightnessctl.sh failed
	echo "$1" > "$bl/brightness"
	if BACKLIGHT_DEVICE="$bl" bash "$repo/brightnessctl.sh" "$2" > /dev/null 2>&1; then cat "$bl/brightness"; else echo ERR; fi
}
r="$(b 0 up) $(b 100 up) $(b 1000 up) $(b 1415 up) $(b 100 down) $(b 3 down) $(b 2 down) $(b 0 down)"
[ "$r" = "2 200 1415 1415 50 2 0 0" ] && ok "brightness steps: $r" || bad "brightness steps: $r"
echo 50 > "$bl/brightness"; chmod 444 "$bl/brightness"
out="$(BACKLIGHT_DEVICE="$bl" bash "$repo/brightnessctl.sh" up 2>&1)"; rc=$?
chmod 644 "$bl/brightness"
[ $rc -eq 1 ] && [[ $out == *90-backlight.rules* ]] && ok "read-only brightness: hint to the udev rule" || bad "read-only (rc=$rc, out=$out)"
out="$(BACKLIGHT_DEVICE="$work/none" bash "$repo/brightnessctl.sh" up 2>&1)"; rc=$?
[ $rc -eq 1 ] && [[ $out == *"not found"* ]] && ok "missing backlight device" || bad "missing device (rc=$rc)"

echo
echo "passed: $pass, failed: $fail"
[ "$fail" -eq 0 ]
