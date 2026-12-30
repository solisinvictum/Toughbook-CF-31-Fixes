#!/bin/bash
#
# Finer backlight control for the Panasonic Toughbook CF-30 and CF-31.
# Every step doubles or halves the brightness, so the low end gets many more
# steps than with the default hotkeys. Bind "brightnessctl.sh up" and
# "brightnessctl.sh down" to your brightness keys.
#
# Writing the brightness needs permission, see 90-backlight.rules / README.
#
set -euo pipefail

dev="${BACKLIGHT_DEVICE:-/sys/class/backlight/intel_backlight}"

usage() {
	echo "Usage: $0 up|down" >&2
	echo "  up    double the brightness" >&2
	echo "  down  halve the brightness" >&2
}

[ "$#" -eq 1 ] || { usage; exit 1; }
if [ ! -r "$dev/brightness" ] || [ ! -r "$dev/max_brightness" ]; then
	echo "Backlight not found: $dev (set BACKLIGHT_DEVICE to another /sys/class/backlight/* device)" >&2
	exit 1
fi

max=$(< "$dev/max_brightness")
cur=$(< "$dev/brightness")

case "$1" in
	up)
		if [ "$cur" -lt 1 ]; then
			new=2
		else
			new=$((cur * 2))
		fi
		[ "$new" -le "$max" ] || new=$max
		;;
	down)
		if [ "$cur" -le 2 ]; then
			new=0
		else
			new=$((cur / 2))
			[ "$new" -ge 2 ] || new=2
		fi
		;;
	*)
		usage
		exit 1
		;;
esac

if [ ! -w "$dev/brightness" ]; then
	echo "No permission to write $dev/brightness." >&2
	echo "Install 90-backlight.rules to /etc/udev/rules.d/, add yourself to the 'video' group and reboot (see README)." >&2
	exit 1
fi

echo "$new" > "$dev/brightness"
