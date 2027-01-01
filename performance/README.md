# CF-31 performance settings

A Python script that gets the most out of the CF-31 on Linux. The CPU cannot be overclocked (turbo ratios and power limits are locked), but the default settings leave a lot unused.

Please read the [downsides](#downsides) first: the CPU gets hotter and some security protections are switched off. Every part can be left out.

## Usage

```
git clone https://github.com/solisinvictum/Toughbook-CF-31-Fixes
cd Toughbook-CF-31-Fixes/performance
sudo ./cf31-performance.py apply
```

Then reboot. It only needs Python 3, no extra packages.

| Command | Purpose |
|---|---|
| `sudo ./cf31-performance.py apply` | Set everything up |
| `sudo ./cf31-performance.py apply --skip mitigations thermal` | Set up everything except these parts. Parts that the script set up before are taken back, parameters you added to the GRUB configuration yourself stay |
| `./cf31-performance.py status` | Show what is active right now |
| `sudo ./cf31-performance.py undo` | Take everything back, then reboot |

## What it changes

| Part | Setting | Effect |
|---|---|---|
| `mitigations` | `mitigations=off i915.mitigations=off` | Switches off the protections against CPU and GPU vulnerabilities, which cost a lot of speed on this generation |
| `thermal` | `thermal.psv=-1` | The kernel no longer throttles at 80 °C, the CPU regulates itself at about 102 °C |
| `governor` | `cpufreq.default_governor=performance` | CPU goes to full clock without delay |
| `gpu` | Minimum clock = maximum clock | Without it the GPU stays near 350 MHz under light load. It still powers down when idle |
| `ssd` | I/O scheduler `none` | Faster single small reads on internal SATA SSDs |
| `firefox` | AV1 and VP9 off, hardware decoding on | Sites deliver H.264, which the GPU can decode |

## Results

Measured with all parts active, before and after:

| Test | Before | After | Change |
|---|---|---|---|
| Sustained full load (stress-ng matrixprod, 120 s, ops/s) | 2204 | 2548 | +16 % |
| CPU, 4 threads (sysbench) | 2830 | 2989 | +6 % |
| CPU, 1 thread (sysbench) | 1042 | 1043 | 0 |
| 7-Zip (MIPS) | 11245 | 12453 | +11 % |
| Process creation (fork/s) | 1784 | 3165 | +77 % |
| Light graphics (glmark2 build, shading, terrain) | 840 | 2640 | 3.1x |
| Firefox and Python cold start (ms) | 929 | 749 | -19 % |
| SSD 4k random read, QD1 (IOPS) | 8713 | 9600 | +10 % |
| SSD sequential (MiB/s) | 271 | 271 | 0 (SATA 3 Gbit/s) |

Heavy 3D load does not get faster.

## Downsides

- **Heat (`thermal`):** the CPU reaches 101 to 102 °C under sustained full load. Leave this part out if your fan or thermal paste is not in good shape.
- **Security (`mitigations`):** malicious code, in the worst case from a website, can more easily read data of other programs. Leave this part out if that matters on your machine.
- **Power profiles (`governor`):** the power profiles of the desktop no longer change the CPU clock.
- **Video (`firefox`):** videos that only exist in AV1 or VP9 do not play on sites that use them for streaming.

## Boot loader

| Boot loader | Behaviour |
|---|---|
| Limine with `limine-entry-tool` (CachyOS) | Only the kernel that is running during `apply` is tuned. A second kernel, for example LTS, keeps its parameters and serves as a fallback |
| GRUB | The parameters apply to all kernels |
| Others | The script shows the parameters, you add them yourself |

With Limine the script copies the current boot parameters into its own entry. If you change your parameters later, reboot with them and run `undo` and `apply` again. The script refuses to copy the parameters of a snapshot, a rescue boot or a different kernel than the tuned one.

`undo` sets the minimum GPU clock to the lowest value of the GPU, which is the usual default.

## Files

| File | Content |
|---|---|
| `/etc/default/limine` or `/etc/default/grub` | Marked block with the kernel parameters |
| `/etc/udev/rules.d/61-cf31-performance.rules` | GPU clock and SSD scheduler |
| `/etc/firefox/policies/policies.json` | Firefox settings. Other policies in the file are kept, settings you already made for these four preferences are not overwritten. Values changed in `about:config` win, `status` does not see them |

If the system does not boot, choose the other kernel in the Limine menu, or remove the parameters in the boot menu editor (key `e` in GRUB and Limine). Then run `undo`.

## Tested

On a CF-31WML73LM (i5-3340M, HD 4000) with CachyOS, kernel 7.3.9 and Limine. GRUB and other CF-31 models are not tested on real hardware. On other computers the script refuses to run, `--force` before the command overrides this.

Tests: `python3 -m unittest`
