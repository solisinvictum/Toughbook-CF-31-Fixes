# Toughbook-CF-31-Fixes
Various Fixes for the Panasonic Toughbook CF-31 (and CF-30) to fix some Issues on Linux.

This repository contains 3 fixes that were necessary to perfect the Linux experience on this device.

These are simple bash scripts, and the audio fix in particular could certainly be fixed more elegantly directly via Pipewire or Pulseaudio. However, I had no success implementing this 100% reliably as different versions of Pipewire (from Debian and Arch for example) seem to act differently. The audio fix now tries a PipeWire profile override first, checks that it works, and falls back to the background script otherwise.

## cf31fix.sh: audio and touchscreen

Run it as your normal user (not root), inside your desktop session:

```
./cf31fix.sh       # choose the fix in a dialog (needs zenity)
./cf31fix.sh -a    # audio fix
./cf31fix.sh -c    # touchscreen fix and calibration
./cf31fix.sh -h    # help
```

The script checks everything it needs before it changes anything and stops with a clear message if something is missing or goes wrong.

### Audio fix (`-a`)

After every restart the speakers are silent. On the CF-30/CF-31 the built-in speakers hang on the ALSA `Headphone` control, and PipeWire's speaker profile (`analog-output-speaker.conf`) switches exactly that control off whenever the speakers are the active output. Saving the mixer state with `alsactl store` does not help, because PipeWire overrides it after boot.

The script tries two fixes, the first that works wins:

1. **PipeWire profile override (preferred).** It copies PipeWire's `analog-output-speaker.conf` to `~/.config/alsa-card-profile/mixer/paths/` and changes only the `[Element Headphone]` section to `switch = on` and `volume = zero` (always 0 dB, the maximum of this control). PipeWire reads this copy instead of its own file. The volume slider of your desktop keeps working through `Master`. The script tests the fix right away: it mutes the channel and restarts PipeWire (sound stops for a moment), which must switch it on again. If an older version installed `audiofix.service`, it is removed.
2. **Background service (fallback).** If PipeWire is not running, its profile is not found, PipeWire does not pick up the copy, or `~/.config/alsa-card-profile/mixer/paths/analog-output-speaker.conf` already exists and was not created by this script, the copy is removed again (an existing file of your own is left alone) and the script installs `~/.config/audiofix.sh` with a systemd user service (`audiofix.service`) that sets the channel to 100% and unmuted every 10 seconds.

Run it with the speakers as the active output (no headphones plugged in), otherwise the test of the first fix cannot succeed.

If a PipeWire update changes its `analog-output-speaker.conf`, the copy in `~/.config` does not get these changes. Running `./cf31fix.sh -a` again makes a fresh copy.

Needs: `amixer` (package `alsa-utils`) and systemd. The first fix needs PipeWire (tested with 1.6) with the `alsa-card-profile` files.

### Touchscreen fix (`-c`)

With libinput, xinput_calibrator calibrates against the current calibration matrix, so the result is wrong. The script resets the matrix, runs xinput_calibrator, computes the libinput calibration matrix from the clicks and applies it. The idea comes from here:

https://wiki.archlinux.org/title/Talk:Calibrating_Touchscreen#Libinput_breaks_xinput_calibrator

After login, an autostart entry (`~/.config/autostart/cf31-touchscreenfix.desktop`) runs `~/.config/touchscreenfix.sh`, which waits for the touch panel and applies the calibration again. This works with any X11 desktop (XFCE, Cinnamon, MATE, KDE on X11, ...). If the calibration is cancelled, the previous matrix is restored and nothing is changed.

Only X11 is supported, xinput does not work under Wayland.

Needs:

| Program | Debian / Ubuntu / Linux Mint | Arch Linux |
|---|---|---|
| xinput | `xinput` | `xorg-xinput` |
| xinput_calibrator | `xinput-calibrator` | `xinput_calibrator` (AUR) |
| xrandr | `x11-xserver-utils` | `xorg-xrandr` |
| bc | `bc` | `bc` |
| zenity (dialog mode only) | `zenity` | `zenity` |

Example for Linux Mint: `sudo apt install alsa-utils xinput xinput-calibrator x11-xserver-utils bc zenity`

### Undo

```
# audio, PipeWire profile override
rm ~/.config/alsa-card-profile/mixer/paths/analog-output-speaker.conf
systemctl --user restart pipewire.service wireplumber.service
# audio, background service
systemctl --user disable --now audiofix.service
rm ~/.config/systemd/user/audiofix.service ~/.config/audiofix.sh
# touchscreen
rm ~/.config/autostart/cf31-touchscreenfix.desktop ~/.config/touchscreenfix.sh
```

Older versions installed the touchscreen fix as `touchscreenfix.service`. Running `./cf31fix.sh -c` again replaces it with the autostart entry.

## brightnessctl.sh: finer backlight steps

Under Windows you can adjust the backlight much more precisely than under Linux. This script doubles or halves the brightness on every step, so the dark end gets many more steps. Bind it to your brightness keys (I deleted the original hotkeys from XFCE and added new ones):

```
./brightnessctl.sh up      # increase brightness
./brightnessctl.sh down    # decrease brightness
```

Writing the brightness needs permission. Install the udev rule from this repository once and add yourself to the `video` group, then reboot:

```
sudo cp 90-backlight.rules /etc/udev/rules.d/
sudo usermod -aG video "$USER"
```

The script uses `/sys/class/backlight/intel_backlight`, set `BACKLIGHT_DEVICE` to use another device.

## Tests

`tests/test.sh` tests both scripts without the real hardware (all external programs are replaced by mocks). Run it as a normal user, it needs `bc`.
