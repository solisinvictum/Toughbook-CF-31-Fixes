"""Run with: python3 -m unittest"""

import contextlib
import importlib.util
import io
import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest import mock

HERE = Path(__file__).parent
spec = importlib.util.spec_from_file_location("perf", HERE / "cf31-performance.py")
perf = importlib.util.module_from_spec(spec)
spec.loader.exec_module(perf)

LIMINE = 'ESP_PATH="/boot"\nKERNEL_CMDLINE[default]+="root=UUID=1 rw quiet"\n'
GRUB = 'GRUB_TIMEOUT=5\nGRUB_CMDLINE_LINUX_DEFAULT="quiet"\n'


class Test(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.commands = []
        self.tools = {"limine-update"}
        self.fail = False
        for name, value in {
            "ROOT": self.root,
            "run": self.run_command,
            "shutil": mock.Mock(which=lambda n: n if n in self.tools else None),
        }.items():
            patch = mock.patch.object(perf, name, value)
            patch.start()
            self.addCleanup(patch.stop)
        output = contextlib.redirect_stdout(io.StringIO())
        output.__enter__()
        self.addCleanup(output.__exit__, None, None, None)
        errors = contextlib.redirect_stderr(io.StringIO())
        errors.__enter__()
        self.addCleanup(errors.__exit__, None, None, None)
        self.put("proc/cmdline", "BOOT_IMAGE=/vmlinuz root=UUID=1 rw quiet\n")
        self.put(f"usr/lib/modules/{os.uname().release}/pkgbase", "linux-test\n")
        for name, clock in {"RP0": 1250, "RPn": 350, "min": 350}.items():
            self.put(f"sys/class/drm/card1/gt_{name}_freq_mhz", f"{clock}\n")

    def run_command(self, *command):
        self.commands.append(command)
        if self.fail and command[0] == "limine-update":
            self.fail = False
            raise perf.Error("failed")

    def put(self, name, text):
        path = self.root / name
        path.parent.mkdir(parents=True, exist_ok=True)
        path.write_text(text)

    def get(self, name):
        return perf.raw(name)

    def test_limine_apply_and_undo(self):
        self.put(perf.LIMINE, LIMINE)
        perf.configure(perf.PARTS)
        text = self.get(perf.LIMINE)
        self.assertTrue(text.startswith(LIMINE))
        self.assertIn(
            'KERNEL_CMDLINE[linux-test]="root=UUID=1 rw quiet mitigations=off '
            "i915.mitigations=off thermal.psv=-1 "
            'cpufreq.default_governor=performance"\n',
            text,
        )
        self.assertIn('ATTR{gt_min_freq_mhz}="1250"', self.get(perf.UDEV_RULE))
        perf.configure([])
        self.assertEqual(self.get(perf.LIMINE), LIMINE)
        self.assertIsNone(self.get(perf.UDEV_RULE))
        self.assertIsNone(self.get(perf.FIREFOX_POLICY))
        self.assertEqual(self.get("sys/class/drm/card1/gt_min_freq_mhz"), "350")

    def test_second_run_changes_nothing(self):
        self.put(perf.LIMINE, LIMINE)
        perf.configure(perf.PARTS)
        text = self.get(perf.LIMINE)
        self.put("proc/cmdline", text.split('linux-test]="')[1].split('"')[0])
        self.commands.clear()
        perf.configure(perf.PARTS)
        self.assertEqual(self.get(perf.LIMINE), text)
        # Only what may have been changed by hand is set again.
        self.assertEqual({c[0] for c in self.commands}, {"udevadm"})

    def test_skip_takes_a_part_back(self):
        self.put(perf.LIMINE, LIMINE)
        perf.configure(perf.PARTS)
        perf.configure(["thermal", "ssd"])
        text = self.get(perf.LIMINE)
        self.assertIn("[linux-test]", text)
        self.assertNotIn("mitigations", text)
        self.assertIn("thermal.psv=-1", text)
        self.assertNotIn("gt_min_freq_mhz", self.get(perf.UDEV_RULE))

    def test_failed_boot_update_restores_the_file(self):
        self.put(perf.LIMINE, LIMINE)
        self.fail = True
        with self.assertRaises(perf.Error):
            perf.configure(perf.PARTS)
        self.assertEqual(self.get(perf.LIMINE), LIMINE)
        self.assertEqual(self.commands[-1], ("limine-update",))

    def test_refuses_unusual_boots_without_changes(self):
        self.put(perf.LIMINE, LIMINE)
        for extra in (
            "rootflags=subvol=/@/.snapshots/3/snapshot",
            "init=/bin/bash",
            "systemd.unit=rescue.target",
            "single",
            'dyndbg="x"',
        ):
            self.put("proc/cmdline", f"root=UUID=1 rw {extra}")
            with self.assertRaises(perf.Error):
                perf.configure(perf.PARTS)
            self.assertEqual(self.get(perf.LIMINE), LIMINE)
            self.assertIsNone(self.get(perf.UDEV_RULE))
            self.assertIsNone(self.get(perf.FIREFOX_POLICY))

    def test_recognizes_a_snapshot_by_its_mount(self):
        self.put(perf.LIMINE, LIMINE)
        self.put("proc/cmdline", "root=UUID=1 rw rootflags=subvolid=258")
        mount = "30 1 0:26 {} / rw,relatime shared:1 - btrfs /dev/sda2 rw\n"
        for root in ("/@/.snapshots/3/snapshot", "/timeshift-btrfs/snapshots/1/@"):
            self.put("proc/self/mountinfo", mount.format(root))
            with self.assertRaises(perf.Error):
                perf.configure(perf.PARTS)
            self.assertEqual(self.get(perf.LIMINE), LIMINE)
        self.put("proc/self/mountinfo", mount.format("/@"))
        perf.configure(perf.PARTS)

    def test_undo_keeps_a_foreign_empty_policy(self):
        self.put(perf.LIMINE, LIMINE)
        for text in ("{}", '{"policies": {}}'):
            self.put(perf.FIREFOX_POLICY, text)
            perf.configure([])
            self.assertEqual(self.get(perf.FIREFOX_POLICY), text)

    def test_status_survives_an_unreadable_policy(self):
        for error in (PermissionError("denied"), perf.Error("not text")):
            with mock.patch.object(perf, "raw", side_effect=error):
                perf.status()
        (self.root / perf.FIREFOX_POLICY).parent.mkdir(parents=True)
        (self.root / perf.FIREFOX_POLICY).write_bytes(b"\xff\xfe")
        perf.status()

    def test_refuses_another_kernel_but_undo_works(self):
        self.put(perf.LIMINE, LIMINE)
        perf.configure(perf.PARTS)
        text = self.get(perf.LIMINE)
        self.put(f"usr/lib/modules/{os.uname().release}/pkgbase", "linux-other\n")
        with self.assertRaises(perf.Error):
            perf.configure(["thermal"])
        self.assertEqual(self.get(perf.LIMINE), text)
        perf.configure([])
        self.assertEqual(self.get(perf.LIMINE), LIMINE)

    def test_undo_continues_after_an_error(self):
        self.put(perf.LIMINE, LIMINE)
        perf.configure(perf.PARTS)
        self.put(perf.FIREFOX_POLICY, "{")
        with self.assertRaises(perf.Error):
            perf.configure([])
        self.assertEqual(self.get(perf.LIMINE), LIMINE)
        self.assertIsNone(self.get(perf.UDEV_RULE))

    def test_undo_fails_without_the_update_command(self):
        self.put(perf.LIMINE, LIMINE)
        perf.configure(perf.PARTS)
        self.tools = set()
        with self.assertRaises(perf.Error):
            perf.configure([])

    def test_skipped_gpu_is_not_touched(self):
        self.put(perf.LIMINE, LIMINE)
        self.put("sys/class/drm/card1/gt_min_freq_mhz", "700")
        perf.configure(["ssd"])
        self.assertEqual(self.get("sys/class/drm/card1/gt_min_freq_mhz"), "700")

    def test_grub(self):
        self.tools = {"grub-mkconfig"}
        (self.root / "boot/grub").mkdir(parents=True)
        self.put(perf.GRUB, GRUB)
        perf.configure(["mitigations"])
        self.assertIn(
            '"$GRUB_CMDLINE_LINUX_DEFAULT mitigations=off i915.mitigations=off"',
            self.get(perf.GRUB),
        )
        self.assertEqual(
            self.commands[-1], ("grub-mkconfig", "-o", "/boot/grub/grub.cfg")
        )
        perf.configure([])
        self.assertEqual(self.get(perf.GRUB), GRUB)

    def test_firefox_keeps_foreign_settings(self):
        mine = {"policies": {"DisableTelemetry": True, "Preferences": {
            "media.av1.enabled": {"Value": True, "Status": "locked"}}}}
        text = perf.firefox_policy(json.dumps(mine), True)
        prefs = json.loads(text)["policies"]["Preferences"]
        self.assertEqual(prefs["media.av1.enabled"]["Value"], True)
        self.assertEqual(len(prefs), 4)
        self.assertEqual(json.loads(perf.firefox_policy(text, False)), mine)
        for bad in ("{", "[]", '{"policies": []}'):
            with self.assertRaises(perf.Error):
                perf.firefox_policy(bad, True)


if __name__ == "__main__":
    unittest.main()
