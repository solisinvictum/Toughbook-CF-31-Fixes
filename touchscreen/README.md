# CF-31 touchscreen calibration

A small app that calibrates the touchscreen of the CF-31. Tap the crosses, enter the administrator password, and the calibration is stored for the whole system and active right away. There is no background service.

- 4, 9, 16 or 25 points (9 is the default), more points measure better
- Points that were tapped wrong are detected and asked again
- Test area to draw on, reset, and a way back to the previous calibration
- English and German, following the system language

## Before you start: BIOS

Press F2 at power-on, open the menu `Main` and set `Touchscreen Mode` to `Tablet Mode`. Only then does the panel show up as a touchscreen (USB ID `0430:056a`). In the mode `Touchscreen Mode` it pretends to be a mouse (`0430:0502`), which the app does not support. The mode `Auto` is untested.

```
lsusb -d 0430:
```

## Install (Arch Linux, CachyOS)

```
git clone https://github.com/solisinvictum/Toughbook-CF-31-Fixes
cd Toughbook-CF-31-Fixes/touchscreen
makepkg -si
```

The build needs Rust 1.95 or newer (pacman installs it if it is missing) and an internet connection for the Rust libraries. It takes about 8 minutes on the CF-31.

Then start `CF-31 Touchscreen` from the application menu.

If you used the old `cf31fix.sh -c` before, undo it first, see [archiv/README.md](../archiv/README.md#undo).

## How it works

| Part | Purpose |
|---|---|
| `cf31-touchscreen` | The app, runs without root. It reads the raw positions from the panel, so an old calibration, display scaling or a second monitor cannot distort the measurement |
| `/usr/lib/cf31-touchscreen/helper` | Runs as root after the password prompt (polkit). It can only store six checked numbers or remove them |
| `70-cf31-touchscreen.rules` | udev rule, lets administrators (group `wheel`) read the panel |
| `/etc/udev/rules.d/99-cf31-touchscreen-calibration.rules` | The stored calibration, written by the helper. It sets `LIBINPUT_CALIBRATION_MATRIX`, which libinput applies on Wayland and X11 |

After storing, the helper reconnects the panel so that the new values apply without a restart. If that fails, it restores the previous state.

Because of the first udev rule, programs started by an administrator can read the touch positions. They cannot fake touches, and keyboard input is not affected.

## Tested

CF-31WML73LM with a 1024x768 display, CachyOS, KDE Plasma 6.8 on Wayland. GNOME, Sway and X11 are untested.

The calibration corrects offset, scale, rotation and skew. A panel that is off in only one spot cannot be corrected this way, the app shows the remaining deviation in millimetres.

## Uninstall

Press `Reset` in the app first, because the stored calibration otherwise stays active. Then:

```
sudo pacman -R cf31-touchscreen
```
