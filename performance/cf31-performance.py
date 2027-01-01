#!/usr/bin/env python3
"""Performance settings for the Panasonic Toughbook CF-31 on Linux.

    sudo ./cf31-performance.py apply [--skip PART ...]
    sudo ./cf31-performance.py status
    sudo ./cf31-performance.py undo
"""

import argparse
import json
import os
import re
import shutil
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path("/")  # replaced by the tests

# Kernel parameters per part, they need a reboot.
KERNEL_PARTS = {
    "mitigations": ["mitigations=off", "i915.mitigations=off"],
    "thermal": ["thermal.psv=-1"],
    "governor": ["cpufreq.default_governor=performance"],
}
PARTS = [*KERNEL_PARTS, "gpu", "ssd", "firefox"]

UDEV_RULE = "etc/udev/rules.d/61-cf31-performance.rules"
FIREFOX_POLICY = "etc/firefox/policies/policies.json"
FIREFOX_PREFS = {
    "media.av1.enabled": False,
    "media.mediasource.vp9.enabled": False,
    "media.hardware-video-decoding.force-enabled": True,
    "media.ffmpeg.vaapi.enabled": True,
}
LIMINE = "etc/default/limine"
GRUB = "etc/default/grub"
BEGIN = "# >>> cf31-performance, managed block, do not edit"
END = "# <<< cf31-performance"
# Boot parameters that only make sense once and must not become permanent.
ONE_TIME = re.compile(
    r"(init|rdinit|systemd\.unit|rd\.break|archiso\w*)(=.*)?|single|rescue|emergency|[1sS]"
)
BLOCK = re.compile(rf"\n?{re.escape(BEGIN)}\n.*?{re.escape(END)}\n", re.S)


class Error(Exception):
    pass


def read(name):
    try:
        return (ROOT / name).read_text().strip()
    except OSError:
        return None


def write(name, text):
    """Replaces a file atomically, keeps mode and owner. `None` removes it."""
    path = (ROOT / name).resolve()
    if text is None:
        path.unlink(missing_ok=True)
        return
    path.parent.mkdir(parents=True, exist_ok=True)
    handle, temp = tempfile.mkstemp(dir=path.parent, prefix=f".{path.name}.")
    try:
        with os.fdopen(handle, "w") as file:
            file.write(text)
            if path.exists():
                old = path.stat()
                os.fchown(file.fileno(), old.st_uid, old.st_gid)
                os.fchmod(file.fileno(), old.st_mode & 0o777)
            else:
                os.fchmod(file.fileno(), 0o644)
            file.flush()
            os.fsync(file.fileno())
        os.replace(temp, path)
    except BaseException:
        Path(temp).unlink(missing_ok=True)
        raise


def raw(name):
    path = ROOT / name
    try:
        return path.read_text() if path.exists() else None
    except UnicodeDecodeError as e:
        raise Error(f"/{name} is not a text file: {e}") from e


def run(*command):
    print("  running", " ".join(command))
    try:
        subprocess.run(command, check=True, stdin=subprocess.DEVNULL)
    except (OSError, subprocess.CalledProcessError) as e:
        raise Error(f"{command[0]} failed: {e}") from e


def gpu():
    """sysfs folder of the Intel GPU, `None` if there is none."""
    for card in sorted((ROOT / "sys/class/drm").glob("card[0-9]")):
        if (card / "gt_RP0_freq_mhz").exists():
            return card
    return None


def gpu_clock(name):
    card = gpu()
    return (card / f"gt_{name}_freq_mhz").read_text().strip() if card else None


# Boot parameters


def without_block(text):
    return BLOCK.sub("", text)


def with_block(text, line):
    return f"{text.rstrip()}\n\n{BEGIN}\n{line}\n{END}\n"


def running_kernel():
    """Package name of the running kernel, as Limine calls its entry."""
    return read(f"usr/lib/modules/{os.uname().release}/pkgbase")


def snapshot_running():
    """Snapper or Timeshift, also if the boot parameters only name a subvolume ID."""
    mounts = [m.split() for m in (read("proc/self/mountinfo") or "").splitlines()]
    roots = [m[3] for m in mounts if len(m) > 4 and m[4] == "/"]
    text = " ".join([read("proc/cmdline") or "", *roots])
    return ".snapshots" in text or "timeshift-btrfs" in text


def limine_config(text, params):
    """Tunes one kernel only, the others keep their parameters as a fallback."""
    plain = without_block(text)
    if not params:
        return plain
    kernel = running_kernel()
    if not kernel:
        raise Error("cannot find the package name of the running kernel")
    old = BLOCK.search(text)
    tuned = old and re.search(r"KERNEL_CMDLINE\[(.+?)\]", old[0])
    if tuned and tuned[1] != kernel:
        raise Error(
            f"{tuned[1]} is tuned, but {kernel} is running. "
            f"Boot {tuned[1]} or run undo first"
        )
    ours = {p for group in KERNEL_PARTS.values() for p in group}
    current = (read("proc/cmdline") or "").split()
    if not any(p.startswith("root=") for p in current):
        raise Error("no root= in /proc/cmdline")
    if snapshot_running():
        raise Error("a snapshot is running, boot the normal system first")
    once = [p for p in current if ONE_TIME.fullmatch(p)]
    if once:
        raise Error(f"booted with {' '.join(once)}, boot normally first")
    if re.search(r'["`$\\]', " ".join(current)):
        raise Error("special characters in /proc/cmdline, cannot copy it safely")
    base = [p for p in current if p not in ours and not p.startswith("BOOT_IMAGE=")]
    line = f'KERNEL_CMDLINE[{kernel}]="{" ".join(base + params)}"'
    return with_block(plain, line)


def grub_config(text, params):
    plain = without_block(text)
    if not params:
        return plain
    value = " ".join(params)
    line = f'GRUB_CMDLINE_LINUX_DEFAULT="$GRUB_CMDLINE_LINUX_DEFAULT {value}"'
    return with_block(plain, line)


def bootloader():
    """Config file, function that changes it and the update command."""
    if (ROOT / LIMINE).exists() and shutil.which("limine-update"):
        return LIMINE, limine_config, ["limine-update"]
    if (ROOT / GRUB).exists():
        if shutil.which("update-grub"):
            return GRUB, grub_config, ["update-grub"]
        for name in ("grub", "grub2"):
            if shutil.which(f"{name}-mkconfig") and (ROOT / "boot" / name).is_dir():
                target = f"/boot/{name}/grub.cfg"
                return GRUB, grub_config, [f"{name}-mkconfig", "-o", target]
    return None


def set_kernel_params(params):
    found = bootloader()
    if not found:
        for name in (LIMINE, GRUB):
            if BEGIN in (raw(name) or ""):
                raise Error(
                    f"/{name} contains our block, but the command that updates "
                    "the boot menu is missing"
                )
        if params:
            print("  Neither Limine (limine-update) nor GRUB found. Add these yourself:")
            print("   ", " ".join(params))
        else:
            print("  Remove the kernel parameters yourself if you added them by hand.")
        return
    name, change, update = found
    old = raw(name)
    new = change(old, params)
    if new == old:
        print(f"  /{name} unchanged")
        return
    write(name, new)
    print(f"  /{name} written")
    try:
        run(*update)
    except Error:
        write(name, old)
        print(f"  /{name} restored, updating the boot menu again", file=sys.stderr)
        run(*update)
        raise


# udev: GPU clock and SSD scheduler


def udev_rule(parts):
    lines = ["# Written by cf31-performance.py, changes will be overwritten."]
    clock = gpu_clock("RP0")
    if "gpu" in parts and clock:
        lines += [
            "# GPU at full clock as soon as it works. It still powers down when idle.",
            'SUBSYSTEM=="drm", KERNEL=="card[0-9]", DRIVERS=="i915", '
            f'ATTR{{gt_min_freq_mhz}}="{clock}"',
        ]
    if "ssd" in parts:
        lines += [
            "# Internal SSD without an I/O scheduler, faster for single small reads.",
            'ACTION=="add|change", KERNEL=="sd[a-z]", ENV{ID_BUS}=="ata", '
            'ATTR{queue/rotational}=="0", ATTR{queue/scheduler}="none"',
        ]
    return "\n".join(lines) + "\n" if len(lines) > 1 else None


def set_udev(parts):
    old = raw(UDEV_RULE)
    new = udev_rule(parts)
    if "gpu" in parts and not gpu():
        print("  no Intel GPU found, GPU part skipped")
    if new == old:
        print(f"  /{UDEV_RULE} unchanged")
        if new:  # the clock or the scheduler may have been changed by hand
            trigger_udev()
        return
    write(UDEV_RULE, new)
    print(f"  /{UDEV_RULE} {'written' if new else 'removed'}")
    if "gpu" not in parts and "gt_min_freq_mhz" in (old or "") and gpu():
        (gpu() / "gt_min_freq_mhz").write_text(gpu_clock("RPn"))
    trigger_udev()


def trigger_udev():
    run("udevadm", "control", "--reload")
    for subsystem in ("block", "drm"):
        run("udevadm", "trigger", "--settle", "--action=change",
            f"--subsystem-match={subsystem}")


# Firefox


def firefox_policy(text, enable):
    """Adds or removes our preferences, everything else in the file stays."""
    try:
        data = json.loads(text) if text else {}
        policies = data.setdefault("policies", {})
        prefs = policies.setdefault("Preferences", {})
        before = len(prefs)
        for name, value in FIREFOX_PREFS.items():
            ours = {"Value": value, "Status": "default"}
            if enable:
                prefs.setdefault(name, ours)
            elif prefs.get(name) == ours:
                del prefs[name]
    except (ValueError, AttributeError, TypeError) as e:
        raise Error(f"/{FIREFOX_POLICY} is not a valid policy file: {e}") from e
    if not enable and len(prefs) == before:
        return text  # nothing of ours in it
    if not prefs:
        del policies["Preferences"]
    if not policies:
        del data["policies"]
    return json.dumps(data, indent=2) + "\n" if data else None


def set_firefox(enable):
    old = raw(FIREFOX_POLICY)
    if not enable and old is None:
        return
    new = firefox_policy(old, enable)
    if new and old and json.loads(new) == json.loads(old):
        print(f"  /{FIREFOX_POLICY} unchanged")
        return
    write(FIREFOX_POLICY, new)
    print(f"  /{FIREFOX_POLICY} {'written' if new else 'removed'}")


# Commands


def configure(parts):
    """Brings the system to exactly these parts, all others are taken back."""
    params = [p for n, ps in KERNEL_PARTS.items() if n in parts for p in ps]
    if "firefox" in parts:  # find a broken file before anything is changed
        firefox_policy(raw(FIREFOX_POLICY), True)
    steps = {
        "Kernel parameters": lambda: set_kernel_params(params),
        "GPU and SSD": lambda: set_udev(parts),
        "Firefox": lambda: set_firefox("firefox" in parts),
    }
    failed = []
    for name, step in steps.items():
        print(name)
        try:
            step()
        except (Error, OSError) as e:
            if parts:
                if name == "Kernel parameters":  # nothing has been changed yet
                    raise
                raise Error(
                    f"{name}: {e}. The steps before are already set up, "
                    "run apply again or undo"
                ) from e
            # undo takes back as much as possible
            print(f"  failed: {e}", file=sys.stderr)
            failed.append(name)
    if failed:
        raise Error(f"not taken back: {', '.join(failed)}")
    print("Done. Reboot to activate everything.")


def status():
    cmdline = (read("proc/cmdline") or "").split()
    rows = [
        (name, all(p in cmdline for p in params), " ".join(params))
        for name, params in KERNEL_PARTS.items()
    ]
    clock, top = gpu_clock("min"), gpu_clock("RP0")
    rows.append(("gpu", bool(top) and clock == top, f"minimum {clock} of {top} MHz"))
    disks = []
    for queue in sorted((ROOT / "sys/block").glob("sd[a-z]/queue")):
        if (queue / "rotational").read_text().strip() == "0":
            active = re.search(r"\[(.+?)\]", (queue / "scheduler").read_text())
            disks.append((queue.parent.name, active[1] if active else "?"))
    text = ", ".join(f"{d}: {s}" for d, s in disks) or "no SATA SSD"
    rows.append(("ssd", any(s == "none" for _, s in disks), text))
    text = "H.264 on the GPU, no AV1 and VP9"
    try:
        prefs = json.loads(raw(FIREFOX_POLICY) or "{}")["policies"]["Preferences"]
        active = all(prefs[n]["Value"] == v for n, v in FIREFOX_PREFS.items())
    except (ValueError, KeyError, TypeError):
        active = False
    except (Error, OSError) as e:
        active, text = False, f"unknown: {e}"
    rows.append(("firefox", active, text))
    for name, active, text in rows:
        print(f"{name:12} {'active' if active else 'off':7} {text}")


def main():
    parser = argparse.ArgumentParser(description="Performance settings for the CF-31")
    parser.add_argument("--force", action="store_true", help="run on another model")
    commands = parser.add_subparsers(dest="command", required=True)
    apply = commands.add_parser("apply", help="set everything up")
    apply.add_argument("--skip", nargs="+", choices=PARTS, default=[], metavar="PART",
                       help=f"leave out: {', '.join(PARTS)}")
    commands.add_parser("status", help="show what is active")
    commands.add_parser("undo", help="take everything back")
    args = parser.parse_args()

    if args.command == "status":
        status()
        return
    model = read("sys/class/dmi/id/product_name") or "unknown"
    if not model.startswith("CF-31") and not args.force:
        raise Error(f"this is not a CF-31 but: {model} (--force runs it anyway)")
    if os.geteuid() != 0:
        raise Error("please run with sudo")
    # sudo may keep the PATH of the user, root must not run programs from there.
    os.environ["PATH"] = "/usr/local/sbin:/usr/local/bin:/usr/sbin:/usr/bin:/sbin:/bin"
    skip = args.skip if args.command == "apply" else PARTS
    configure([p for p in PARTS if p not in skip])


if __name__ == "__main__":
    try:
        main()
    except (Error, OSError) as e:
        sys.exit(f"Error: {e}")
