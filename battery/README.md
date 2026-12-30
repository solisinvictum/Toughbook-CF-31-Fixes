# CF-31 battery

An app and a command that show what the CF-31 knows about its battery, similar to Panasonic's PC Information Viewer on Windows. Linux itself only shows a part of it: the charge cycles are always 0 there, and date and temperature are missing.

- Date of manufacture and age
- Charge cycles (see below)
- Capacity when new, when full and now, health in percent
- Temperature, voltage, power, remaining time
- Model, serial number, cell type and the Battery ID as shown by Panasonic
- History of charge cycles and full capacity, at most one entry per day
- A second battery, if there is one
- English and German, following the system language

It only reads. Nothing is written to the battery or to the embedded controller.

## Install (Arch Linux, CachyOS)

```
git clone https://github.com/solisinvictum/Toughbook-CF-31-Fixes
cd Toughbook-CF-31-Fixes/battery
makepkg -si
```

The build needs Rust 1.95 or newer (pacman installs it if it is missing) and an internet connection for the Rust libraries.

## Use

Start `CF-31 Battery` from the application menu, or use the terminal:

```
cf31-battery            # all values
cf31-battery --watch    # keep showing
cf31-battery --json     # for scripts
cf31-battery history    # charge cycles and full capacity over time
```

## How it works

The values are in the registers of the embedded controller, which only root can read. The service `cf31-battery` reads them once a minute through the kernel module `ec_sys`, whose option for writing stays off. It stores a copy in `/run/cf31-battery/registers` and the history in `/var/lib/cf31-battery/history.csv`. App and command read these files, so they need no password.

The service only starts on a CF-31.

## How reliable the values are

- Capacities, voltage, power, model, serial number and cell type: the ACPI tables of the CF-31 describe these registers, and the values match the ones from the kernel.
- Date and temperature: not documented, but the values are plausible.
- Charge cycles: position and size fit, but there is no proof yet. That is why the app says "probably". The history shows whether the number rises with use.
- Health is the full capacity compared to a new battery. The battery measures its full capacity itself. If it has not done so for a long time, it still reports 100 %. The app points this out from 200 cycles on.

Not included: recalibrating the battery, the date of the last recalibration and a charge limit.

## Tested

CF-31WML73LM (mk4) with one CF-VZSU46, CachyOS, KDE Plasma 6.8 on Wayland. A second battery and other generations of the CF-31 are untested.

## Uninstall

```
sudo pacman -R cf31-battery
sudo rm -r /var/lib/cf31-battery    # also deletes the history
```
