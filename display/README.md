# CF-31 display scaling

A small app that gives you more room on the 1024x768 screen of the CF-31. You choose a scale below 100 % and see the virtual resolution you get. Text stays as sharp as the panel allows.

| Scale | Virtual resolution |
|---|---|
| 100 % | 1024x768 |
| 80 % | 1280x960 |
| 66.7 % | 1536x1152 |
| 53.3 % | 1920x1440 |
| 50 % | 2048x1536 |

The slider also allows the values in between. The sizes in the table need no rounding.

- Preview of the text size before you apply a scale
- A new scale is taken back after 15 seconds unless you confirm it
- Font smoothing: greyscale or subpixel, with adjustable hinting. `System default` brings back your earlier KDE and GTK settings
- A message if KDE changes the touchscreen calibration while scaling
- English and German, following the system language

Everything gets smaller: at 50 %, a letter has half as many pixels in each direction. No setting can bring those back.

## Install (Arch Linux, CachyOS)

You need KDE Plasma on Wayland.

```
git clone https://github.com/solisinvictum/Toughbook-CF-31-Fixes
cd Toughbook-CF-31-Fixes/display
makepkg -si
```

The build needs Rust 1.95 or newer (pacman installs it if it is missing) and an internet connection for the Rust libraries.

Start `CF-31 Display` from the application menu, tick `Draw KDE sharp`, enter the administrator password, then log out and in again.

## What "Draw KDE sharp" does

KWin tells every program the scale, so that it can draw in the pixels of the panel. Firefox does that. Qt, the library behind KDE, does not go below 100 %: it draws too large, KWin shrinks the picture, and text gets soft.

The switch creates a copy of `libQt6WaylandClient.so.6` in `/var/lib/cf31-display/qt` with one changed byte, which removes this limit. The original file is not touched. A script in `/etc/xdg/plasma-workspace/env` makes the KDE session prefer the copy through `LD_LIBRARY_PATH`. This affects all programs of the session that use the Qt 6 of the system.

After every update of Qt, a pacman hook creates the copy again. If the code in Qt has changed and the byte cannot be found safely, the copy is removed. KDE then works normally and is only softer below 100 %.

If KDE does not start, log in on a text console (Ctrl+Alt+F3) and switch it off:

```
sudo /usr/lib/cf31-display/helper off
```

## What stays soft

| Programs | Below 100 % |
|---|---|
| KDE, Qt 6 | sharp with the switch, otherwise soft |
| Firefox | sharp |
| GTK 3 (for example CachyOS Hello) | soft, GTK 3 only knows whole numbers |
| X11 programs | soft, they draw at 100 % |

## Tested

CF-31WML73LM, CachyOS, KDE Plasma 6.8 on Wayland, Qt 6.12.1. The touchscreen was checked with simulated touches at 100, 80, 66.7 and 50 %: the position on the screen stays the same, a calibration remains valid. External monitors, GTK 4 and Flatpak programs are untested.

## Uninstall

Choose 100 % and the system default for the fonts in the app first, both stay as they are otherwise. Then:

```
sudo pacman -R cf31-display
```
