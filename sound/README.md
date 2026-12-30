# CF-31 sound fix

The built-in speakers of the CF-31 are silent under PipeWire. They depend on the ALSA control `Headphone`, but PipeWire's speaker profile switches exactly this control off.

This package adds a sound profile for the CF-31 that keeps `Headphone` on at 0 dB while the speakers are in use. There is no background service and no script, PipeWire does it by itself. The volume slider and mute work as usual.

## Install (Arch Linux, CachyOS)

```
git clone https://github.com/solisinvictum/Toughbook-CF-31-Fixes
cd Toughbook-CF-31-Fixes/sound
makepkg -si
```

Then reboot, or activate it right away:

```
sudo udevadm trigger --action=change --subsystem-match=sound
systemctl --user restart wireplumber
```

If you used the old `cf31fix.sh -a` before, undo it first, see [archiv/README.md](../archiv/README.md#undo).

## How it works

| File | Purpose |
|---|---|
| `91-cf31-sound.rules` | udev rule, assigns the profile set to the internal sound card, only on a CF-31 |
| `cf31-profile-set.conf` | PipeWire's default profile set with the CF-31 speaker path |
| `cf31-output-speaker.conf` | PipeWire's speaker path with `Headphone` switched on |

Both profile files include PipeWire's originals and only override what is different, so changes from PipeWire updates still apply. No file of another package is replaced.

## Check

```
udevadm info /sys/class/sound/card0 | grep ACP_PROFILE_SET
amixer -c0 get Headphone
```

The first command must show `cf31.conf`, the second one `[100%]` and `[on]` while the speakers are active.

Tested on a CF-31WML73LM (Realtek ALC269VC) with PipeWire 1.6.12 and WirePlumber 0.5.21.

## Uninstall

```
sudo pacman -R cf31-sound
```

Then reboot.
