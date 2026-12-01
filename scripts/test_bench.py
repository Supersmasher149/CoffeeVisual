#!/usr/bin/env python3
"""Unit tests for the pure parts of bench.py: python3 scripts/test_bench.py"""
import os
import sys
import time
import unittest

sys.path.insert(0, os.path.dirname(os.path.abspath(__file__)))
import bench  # noqa: E402

SUMMARY = ("BENCH_SUMMARY beans=3000 phase=cool frames=3500 avg_fps=175.2 low1_fps=71.0 "
           "avg_ms=5.71 max_ms=20.10 animate_ms=0.310 physics_ms=2.200")
PHYS = "PHYS_TICK t=3 active=100 asleep=2900 below_floor=0 outside_wall=2 in_arm=1 max_speed=1.50 ke=0.1"


class Parsing(unittest.TestCase):
    def test_summary(self):
        s = bench.parse_summary(SUMMARY)
        self.assertEqual(s["beans"], 3000)
        self.assertEqual(s["phase"], "cool")
        self.assertAlmostEqual(s["low1_fps"], 71.0)
        self.assertAlmostEqual(s["physics_ms"], 2.2)

    def test_other_lines_ignored(self):
        self.assertIsNone(bench.parse_summary("BENCH_TICK t=1 fps=60"))
        self.assertIsNone(bench.parse_summary(""))
        self.assertEqual(bench.parse_tick("BENCH_TICK t=1 fps=60.0 max_ms=3.5 animate_ms=0.1")["max_ms"], 3.5)

    def test_phys_worst(self):
        ticks = [bench.parse_phys_tick(PHYS), bench.parse_phys_tick(PHYS.replace("below_floor=0", "below_floor=5"))]
        self.assertEqual(bench.worst_phys(ticks), {"below_floor": 5, "outside_wall": 2, "in_arm": 1})
        self.assertEqual(bench.worst_phys([]), {"below_floor": 0, "outside_wall": 0, "in_arm": 0})

    def test_size_and_cputime(self):
        self.assertEqual(bench.parse_size("3G"), 3 * 1024 ** 3)
        self.assertEqual(bench.parse_size("512m"), 512 * 1024 ** 2)
        with self.assertRaises(ValueError):
            bench.parse_size("lots")
        self.assertAlmostEqual(bench.parse_cputime("1:02.50"), 62.5)
        self.assertAlmostEqual(bench.parse_cputime("1:01:02.50"), 3662.5)
        self.assertIsNone(bench.parse_cputime(" "))


class Maths(unittest.TestCase):
    def test_median(self):
        self.assertEqual(bench.median([3, 1, 2]), 2)
        self.assertEqual(bench.median([1, 2, 3, 10]), 2.5)
        self.assertEqual(bench.median([None, 4]), 4)
        self.assertIsNone(bench.median([]))

    def test_aggregate(self):
        base = {"beans": 300, "phase": "cool", "physics": "custom"}
        runs = [dict(base, low1_fps=f, peak_rss_mb=r, stability={"below_floor": b}, noisy=n)
                for f, r, b, n in [(50, 400, 0, False), (70, 500, 3, True), (60, 450, 1, False)]]
        row = bench.aggregate(runs)
        self.assertEqual(row["low1_fps"], 60)
        self.assertEqual(row["peak_rss_mb"], 500)
        self.assertEqual(row["stability"]["below_floor"], 3)
        self.assertTrue(row["noisy"])
        self.assertIsNone(row["tripped"])
        runs[1]["tripped"] = "RSS"
        self.assertEqual(bench.aggregate(runs)["tripped"], "RSS")

    def test_noisy(self):
        self.assertTrue(bench.is_noisy(9.0, 8))
        self.assertFalse(bench.is_noisy(8.0, 8))
        self.assertFalse(bench.is_noisy(None, 8))


class Comparison(unittest.TestCase):
    def row(self, low, avg=100, beans=300):
        return {"beans": beans, "phase": "cool", "physics": "custom", "low1_fps": low,
                "avg_fps": avg, "peak_rss_mb": 500}

    def test_pct(self):
        self.assertAlmostEqual(bench.pct_change(90, 100), -10.0)
        self.assertIsNone(bench.pct_change(1, 0))
        self.assertIsNone(bench.pct_change(None, 5))

    def test_regression_threshold(self):
        self.assertFalse(bench.regressed(-10.0, 10))      # exactly at threshold: ok
        self.assertTrue(bench.regressed(-10.1, 10))
        self.assertFalse(bench.regressed(25.0, 10))       # faster is never a regression
        self.assertFalse(bench.regressed(None, 10))

    def test_compare_rows(self):
        base = [self.row(100), self.row(100, beans=1000)]
        now = [self.row(85), self.row(95, beans=1000), self.row(50, beans=5000)]
        comps = bench.compare_rows(now, base, 10)
        self.assertEqual([c["regression"] for c in comps], [True, False, False])
        self.assertIsNone(comps[2]["baseline"])
        self.assertAlmostEqual(comps[0]["d_low1"], -15.0)
        table = bench.comparison_table(comps, 10)
        self.assertIn("REGRESSION", table)
        self.assertIn("no baseline", table)

    def test_markdown_row_count(self):
        rows = [dict(self.row(60), physics="custom", stability={}, tripped="x")]
        self.assertEqual(len(bench.markdown_table(rows).splitlines()), 3)


class PeakRss(unittest.TestCase):
    def test_reap_returns_kernel_peak_of_a_finished_child(self):
        import subprocess
        import sys
        # The child touches ~200 MB and exits; the kernel still reports its peak.
        code = "b = bytearray(200 * 2**20); b[::4096] = b'x' * len(b[::4096])"
        p = subprocess.Popen([sys.executable, "-c", code])
        peak = None
        for _ in range(200):
            peak = bench.reap(p)
            if p.returncode is not None:
                break
            time.sleep(0.1)
        self.assertEqual(p.returncode, 0)
        self.assertGreater(peak, 150 * 2**20)

    def test_reap_of_a_running_child_is_none_then_blocking_gets_it(self):
        import subprocess
        import sys
        p = subprocess.Popen([sys.executable, "-c", "import time; time.sleep(30)"])
        self.assertIsNone(bench.reap(p))
        p.kill()
        self.assertGreater(bench.reap(p, block=True), 0)
        self.assertIsNotNone(p.returncode)


class Watchdog(unittest.TestCase):
    ok = dict(footprint_bytes=10**9, max_footprint=4 * 1024 ** 3, pressure=1, free_pct=40, since_output=1, max_frame_ms=20,
              elapsed=10, limit=50, free_gb=100, min_free_gb=5, started_ticks=True)

    def verdict(self, **kw):
        return bench.watchdog_verdict(**{**self.ok, **kw})

    def test_ok(self):
        self.assertIsNone(self.verdict())

    def test_each_trip(self):
        self.assertIn("footprint", self.verdict(footprint_bytes=5 * 1024 ** 3))
        self.assertIn("critical", self.verdict(pressure=4))
        self.assertIn("free memory", self.verdict(free_pct=5))
        self.assertIn("frame", self.verdict(max_frame_ms=2500))
        self.assertIn("no output", self.verdict(since_output=6))
        self.assertIn("passed", self.verdict(elapsed=51))
        self.assertIn("disk", self.verdict(free_gb=4))

    def test_warn_pressure_alone_does_not_trip(self):
        # Other apps cause "warn" on a busy machine; the app's own footprint and
        # critical pressure are the real signals.
        self.assertIsNone(self.verdict(pressure=2))
        self.assertIsNone(self.verdict(pressure=2, footprint_bytes=3 * 1024 ** 3))
        self.assertIsNone(self.verdict(pressure=None, free_pct=None))

    def test_footprint_not_rss_is_what_counts(self):
        # 1.5 GB resident but 5 GB footprint (GPU memory) must trip.
        self.assertIn("footprint", self.verdict(footprint_bytes=5 * 1024 ** 3))
        self.assertIsNone(self.verdict(footprint_bytes=1536 * 1024 ** 2))

    def test_startup_grace(self):
        self.assertIsNone(self.verdict(started_ticks=False, since_output=20))
        self.assertIn("after start", self.verdict(started_ticks=False, since_output=61))


class Footprint(unittest.TestCase):
    def test_parse_footprint_text(self):
        self.assertEqual(bench.parse_footprint_text("x [1]: 64-bit    Footprint: 5225 MB (16384 bytes per page)"), 5225 * 2**20)
        self.assertEqual(bench.parse_footprint_text("Footprint: 1.5 GB"), int(1.5 * 2**30))
        self.assertIsNone(bench.parse_footprint_text(""))

    @unittest.skipUnless(sys.platform == "darwin", "macOS only")
    def test_own_process_footprint(self):
        fp = bench.footprint_bytes(os.getpid())
        self.assertGreater(fp, 5 * 2**20)


class Args(unittest.TestCase):
    def test_defaults_and_lists(self):
        a = bench.parse_args(["--beans", "3000,300", "--physics", "custom,off"])
        self.assertEqual(a.beans_list, [300, 3000])
        self.assertEqual(a.physics_list, ["custom", "off"])
        self.assertEqual(a.max_footprint_bytes, 4 * 1024 ** 3)
        self.assertEqual(bench.parse_args(["--max-rss", "2G"]).max_footprint_bytes, 2 * 1024 ** 3)


if __name__ == "__main__":
    unittest.main()
