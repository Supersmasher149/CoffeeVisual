#!/usr/bin/env python3
"""CoffeeVisual performance test: frame rate and memory, one command, safely.

Builds the app once, then runs the binary directly in its built-in bench mode
(COFFEEVISUAL_BENCH) for each point of a ladder of bean counts, one app at a
time, with a watchdog that kills the app before it can freeze the machine.

Examples
  scripts/bench.py --beans 300,3000 --phases cool --secs 8      quick check
  scripts/bench.py                                              full ladder
  scripts/bench.py --baseline bench-results/baseline.json       compare
  scripts/bench.py --save-baseline bench-results/baseline.json  record one

Runs headless by default (no window, never takes focus; --windowed opts out).

Python 3 standard library only. macOS only (uses sysctl, ps, ioreg).
"""
import argparse
import atexit
import datetime
import fcntl
import json
import os
import re
import shutil
import signal
import statistics
import subprocess
import sys
import tempfile
import threading
import time

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
APP = "coffee_visual"
LOCK_PATH = os.path.join(tempfile.gettempdir(), "coffeevisual-bench.lock")

# Metrics that get a median over --repeat runs.
NUMERIC = ["avg_fps", "low1_fps", "avg_ms", "max_ms", "animate_ms", "physics_ms",
           "cpu_pct", "gpu_pct", "load1_before"]


# --------------------------------------------------------------------------
# Pure helpers (unit tested in test_bench.py)
# --------------------------------------------------------------------------

def parse_kv_line(line, tag):
    """`TAG a=1 b=x ...` -> {"a": 1.0, "b": "x"}; None if the tag differs."""
    parts = line.strip().split()
    if not parts or parts[0] != tag:
        return None
    out = {}
    for p in parts[1:]:
        if "=" not in p:
            continue
        k, v = p.split("=", 1)
        try:
            out[k] = float(v)
        except ValueError:
            out[k] = v
    return out


def parse_summary(line):
    return parse_kv_line(line, "BENCH_SUMMARY")


def parse_tick(line):
    return parse_kv_line(line, "BENCH_TICK")


def parse_phys_tick(line):
    return parse_kv_line(line, "PHYS_TICK")


def worst_phys(ticks):
    """Worst stability counts over a list of parsed PHYS_TICK dicts."""
    out = {"below_floor": 0, "outside_wall": 0, "in_arm": 0}
    for t in ticks:
        for k in out:
            out[k] = max(out[k], int(t.get(k, 0) or 0))
    return out


def median(values):
    vals = [v for v in values if v is not None]
    return statistics.median(vals) if vals else None


def parse_size(text):
    """'3G' -> bytes; accepts K/M/G/T suffix (powers of 1024), plain bytes."""
    m = re.fullmatch(r"\s*([\d.]+)\s*([KMGT]?)B?\s*", text.upper())
    if not m:
        raise ValueError(f"bad size: {text!r}")
    return int(float(m.group(1)) * 1024 ** "_KMGT".index(m.group(2) or "_"))


def parse_cputime(text):
    """ps TIME ('1:02.50' or '1:02:03.50') -> seconds, None if empty."""
    text = text.strip()
    if not text:
        return None
    secs = 0.0
    for part in text.split(":"):
        secs = secs * 60 + float(part)
    return secs


def parse_int_list(text, name):
    try:
        vals = [int(x) for x in text.split(",") if x.strip()]
    except ValueError:
        raise SystemExit(f"--{name}: expected comma-separated integers, got {text!r}")
    if not vals or any(v <= 0 for v in vals):
        raise SystemExit(f"--{name}: need positive integers")
    return sorted(set(vals))


def is_noisy(load1, cores):
    return load1 is not None and load1 > cores


def row_key(row):
    return (row["physics"], row["phase"], int(row["beans"]))


def aggregate(runs):
    """Combine the repeats of one point into a row (medians; worst for the rest)."""
    row = {k: runs[0][k] for k in ("beans", "phase", "physics")}
    row["repeats"] = len(runs)
    row["mode"] = runs[0].get("mode")
    for k in NUMERIC:
        row[k] = median([r.get(k) for r in runs])
    rss = [r.get("peak_rss_mb") for r in runs if r.get("peak_rss_mb") is not None]
    row["peak_rss_mb"] = max(rss) if rss else None
    fps_ = [r.get("peak_footprint_mb") for r in runs if r.get("peak_footprint_mb") is not None]
    row["peak_footprint_mb"] = max(fps_) if fps_ else None
    row["stability"] = worst_phys([r.get("stability", {}) for r in runs])
    row["tripped"] = next((r["tripped"] for r in runs if r.get("tripped")), None)
    row["noisy"] = any(r.get("noisy") for r in runs)
    row["load1_before"] = max([r.get("load1_before") or 0 for r in runs])
    row["top_before"] = runs[0].get("top_before", [])
    return row


def pct_change(new, old):
    if new is None or old is None or old == 0:
        return None
    return (new - old) / old * 100.0


def compare_rows(rows, baseline_rows, fail_over):
    """Per-row comparison. A row regresses when its 1%-low fps falls by more
    than `fail_over` percent. Returns a list of dicts (one per current row)."""
    base = {row_key(r): r for r in baseline_rows}
    out = []
    for r in rows:
        b = base.get(row_key(r))
        c = {"key": row_key(r), "row": r, "baseline": b, "regression": False}
        if b is not None:
            c["d_low1"] = pct_change(r.get("low1_fps"), b.get("low1_fps"))
            c["d_avg"] = pct_change(r.get("avg_fps"), b.get("avg_fps"))
            c["d_rss"] = pct_change(r.get("peak_rss_mb"), b.get("peak_rss_mb"))
            c["regression"] = regressed(c["d_low1"], fail_over)
        out.append(c)
    return out


def regressed(d_low1, fail_over):
    return d_low1 is not None and d_low1 < -abs(fail_over)


def fmt(v, digits=1, none="-"):
    if v is None:
        return none
    return f"{v:.{digits}f}"


def fmt_pct(v):
    return "-" if v is None else f"{v:+.1f}%"


def markdown_table(rows):
    head = ("| mode | physics | phase | beans | avg fps | 1%-low fps | avg ms | max ms | animate ms "
            "| physics ms | peak footprint MB | peak RSS MB | CPU % | GPU % | below floor/outside wall/in arm | note |")
    lines = [head, "|" + "---|" * 16]
    for r in rows:
        s = r.get("stability") or {}
        notes = []
        if r.get("tripped"):
            notes.append("TRIPPED: " + r["tripped"])
        if r.get("noisy"):
            notes.append("noisy")
        lines.append("| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {}/{}/{} | {} |".format(
            r.get("mode") or "?", r["physics"], r["phase"], r["beans"], fmt(r.get("avg_fps")), fmt(r.get("low1_fps")),
            fmt(r.get("avg_ms"), 2), fmt(r.get("max_ms"), 1), fmt(r.get("animate_ms"), 3),
            fmt(r.get("physics_ms"), 3), fmt(r.get("peak_footprint_mb"), 0), fmt(r.get("peak_rss_mb"), 0), fmt(r.get("cpu_pct"), 0),
            fmt(r.get("gpu_pct"), 0), s.get("below_floor", 0), s.get("outside_wall", 0),
            s.get("in_arm", 0), "; ".join(notes)))
    return "\n".join(lines)


def comparison_table(comps, fail_over):
    lines = ["| physics | phase | beans | 1%-low now | 1%-low base | change | avg fps now | avg fps base "
             "| change | RSS change | verdict |", "|" + "---|" * 11]
    for c in comps:
        r, b = c["row"], c["baseline"]
        if b is None:
            verdict = "no baseline"
        elif c["regression"]:
            verdict = f"REGRESSION (>{fail_over:g}% worse)" + (" (noisy run)" if r.get("noisy") else "")
        else:
            verdict = "ok"
        if b is not None and r.get("mode") != b.get("mode"):
            verdict += f" (mode differs: {r.get('mode')} vs baseline {b.get('mode')})"
        lines.append("| {} | {} | {} | {} | {} | {} | {} | {} | {} | {} | {} |".format(
            *c["key"], fmt(r.get("low1_fps")), fmt(b and b.get("low1_fps")), fmt_pct(c.get("d_low1")),
            fmt(r.get("avg_fps")), fmt(b and b.get("avg_fps")), fmt_pct(c.get("d_avg")),
            fmt_pct(c.get("d_rss")), verdict))
    return "\n".join(lines)


# macOS memory pressure levels (kern.memorystatus_vm_pressure_level).
PRESSURE_WARN, PRESSURE_CRITICAL = 2, 4
# Whole-machine free memory (memory_pressure -Q) under this percentage is danger
# whatever the app's own size is.
MIN_FREE_PCT = 8


def watchdog_verdict(*, footprint_bytes, max_footprint, pressure, since_output, max_frame_ms, elapsed,
                     limit, free_gb, min_free_gb, started_ticks, startup_grace=60.0,
                     free_pct=None, min_free_pct=MIN_FREE_PCT):
    """The reason to kill the app now, or None. Pure so it can be tested.

    Memory trips are: the app's own physical footprint (the figure macOS memory
    pressure and Activity Monitor count, GPU memory included; RSS misses it) over
    the limit; macOS pressure at critical; whole-machine free memory under
    min_free_pct. Pressure at "warn" alone does not trip: other apps cause it and
    macOS handles it by purging caches."""
    if footprint_bytes is not None and footprint_bytes > max_footprint:
        return (f"app memory footprint {footprint_bytes / 2**20:.0f} MB over limit "
                f"{max_footprint / 2**20:.0f} MB")
    if pressure is not None and pressure >= PRESSURE_CRITICAL:
        return f"macOS memory pressure level {pressure} (critical)"
    if free_pct is not None and free_pct < min_free_pct:
        return f"machine free memory {free_pct}% under {min_free_pct}%"
    if max_frame_ms is not None and max_frame_ms > 2000:
        return f"frame took {max_frame_ms:.0f} ms (over 2 s)"
    if started_ticks and since_output > 5:
        return f"no output for {since_output:.0f} s"
    if not started_ticks and since_output > startup_grace:
        return f"no bench output {since_output:.0f} s after start"
    if elapsed > limit:
        return f"run passed {limit:.0f} s"
    if free_gb is not None and free_gb < min_free_gb:
        return f"free disk {free_gb:.1f} GB under {min_free_gb:g} GB"
    return None


# --------------------------------------------------------------------------
# System probes
# --------------------------------------------------------------------------

def sh(cmd, timeout=10):
    try:
        return subprocess.run(cmd, capture_output=True, text=True, timeout=timeout).stdout
    except (OSError, subprocess.SubprocessError):
        return ""


def cores():
    return os.cpu_count() or 1


def load1():
    try:
        return os.getloadavg()[0]
    except OSError:
        return None


def free_disk_gb(path):
    path = path if os.path.exists(path) else os.path.dirname(path) or "/"
    return shutil.disk_usage(path).free / 2**30


def memory_pressure_level():
    """1 normal, 2 warn, 4 critical (kern.memorystatus_vm_pressure_level)."""
    out = sh(["sysctl", "-n", "kern.memorystatus_vm_pressure_level"]).strip()
    if out.isdigit():
        return int(out)
    out = sh(["memory_pressure", "-Q"])  # fallback: "... free percentage: N%"
    m = re.search(r"free percentage:\s*(\d+)", out)
    if m:
        pct = int(m.group(1))
        return 4 if pct < 10 else 2 if pct < 25 else 1
    return None


def footprint_bytes(pid):
    """The process's physical footprint in bytes: what memory pressure counts,
    including GPU (IOAccelerator) memory that RSS leaves out. Reads
    ri_phys_footprint through libproc; falls back to the `footprint` tool."""
    global _libproc
    try:
        if _libproc is None:
            import ctypes
            import ctypes.util
            _libproc = ctypes.CDLL(ctypes.util.find_library("proc"))
        import ctypes
        buf = (ctypes.c_uint64 * 64)()
        # RUSAGE_INFO_V2 = 2: ri_resident_size is word 8, ri_phys_footprint word 9.
        if _libproc.proc_pid_rusage(int(pid), 2, ctypes.byref(buf)) == 0 and buf[9]:
            return int(buf[9])
    except (OSError, AttributeError, TypeError):
        pass
    return parse_footprint_text(sh(["footprint", "-p", str(pid)]))


_libproc = None


def parse_footprint_text(text):
    """Bytes from the `footprint -p` header ('Footprint: 5225 MB'), or None."""
    m = re.search(r"Footprint:\s*([\d.]+)\s*([KMGT]?)B", text)
    if not m:
        return None
    return int(float(m.group(1)) * 1024 ** "_KMGT".index(m.group(2) or "_"))


def free_memory_percent():
    """Whole-machine free memory percentage from `memory_pressure -Q`, or None."""
    m = re.search(r"free percentage:\s*(\d+)%", sh(["memory_pressure", "-Q"]))
    return int(m.group(1)) if m else None


def rss_bytes(pid):
    out = sh(["ps", "-o", "rss=", "-p", str(pid)]).strip()
    return int(out) * 1024 if out.isdigit() else None


def maxrss_bytes(ru):
    """Peak resident bytes from a wait4 rusage (macOS reports bytes, Linux KB)."""
    return ru.ru_maxrss if sys.platform == "darwin" else ru.ru_maxrss * 1024


def reap(p, block=False):
    """wait4 the child so the kernel's own peak-RSS figure comes back with it (the
    1 s `ps` poll misses short spikes). Returns the peak in bytes, or None while the
    child still runs (or was already reaped by someone else)."""
    try:
        pid, status, ru = os.wait4(p.pid, 0 if block else os.WNOHANG)
    except ChildProcessError:
        return None
    if pid == 0:
        return None
    p.returncode = os.waitstatus_to_exitcode(status)
    return maxrss_bytes(ru)


def cpu_seconds(pid):
    try:
        return parse_cputime(sh(["ps", "-o", "time=", "-p", str(pid)]))
    except ValueError:
        return None


def gpu_percent():
    m = re.search(r'"Device Utilization %"\s*=\s*(\d+)', sh(["ioreg", "-r", "-d", "1", "-c", "IOAccelerator"]))
    return int(m.group(1)) if m else None


def app_pids():
    pids = []
    for line in sh(["ps", "-Ao", "pid=,comm="]).splitlines():
        parts = line.strip().split(None, 1)
        if len(parts) == 2 and os.path.basename(parts[1]) == APP and int(parts[0]) != os.getpid():
            pids.append(int(parts[0]))
    return pids


def top_processes(n=3):
    out = []
    for line in sh(["ps", "-Ao", "pcpu=,comm=", "-r"]).splitlines():
        parts = line.strip().split(None, 1)
        if len(parts) == 2 and os.path.basename(parts[1]) != APP:
            out.append(f"{parts[0]}% {os.path.basename(parts[1])[:40]}")
        if len(out) >= n:
            break
    return out


def git_info():
    def git(*a):
        return sh(["git", "-C", ROOT, *a]).strip()
    return {"commit": git("rev-parse", "--short", "HEAD") or None,
            "dirty": bool(git("status", "--porcelain", "--untracked-files=no"))}


def log(msg):
    print(msg, file=sys.stderr, flush=True)


# --------------------------------------------------------------------------
# Running
# --------------------------------------------------------------------------

class Runner:
    def __init__(self, args, binary):
        self.args, self.binary, self.child = args, binary, None
        self.stop = False

    def kill_child(self):
        if self.child and self.child.poll() is None:
            self.child.kill()
            try:
                self.child.wait(timeout=5)
            except subprocess.TimeoutExpired:
                pass

    def wait_for_others(self):
        """One app at a time: wait for other coffee_visual processes (ours or
        another task's) to finish; give up after --wait-others seconds."""
        t0, told = time.time(), 0
        while app_pids():
            if time.time() - t0 > self.args.wait_others:
                raise SystemExit(f"another {APP} (pid {app_pids()}) is still running after "
                                 f"{self.args.wait_others:g} s; not starting")
            if time.time() - told > 30:
                log(f"waiting: another {APP} is running (pid {app_pids()}); not skewing its numbers")
                told = time.time()
            time.sleep(2)

    def wait_pressure(self):
        """Never start while macOS memory pressure is critical or the machine is
        nearly out of free memory (the watchdog would kill the run at once);
        wait, with a cap. Warn level alone is not a reason to wait."""
        t0 = time.time()
        while (memory_pressure_level() or 1) >= PRESSURE_CRITICAL or (
                (free_memory_percent() or 100) < MIN_FREE_PCT):
            if time.time() - t0 > self.args.wait_quiet_max:
                raise SystemExit("macOS memory pressure stayed critical or free memory low; not starting")
            log("waiting for memory pressure to ease (critical or low free memory) ...")
            time.sleep(10)

    def wait_quiet(self):
        self.wait_pressure()
        if not self.args.wait_quiet:
            return
        t0 = time.time()
        while (load1() or 0) > cores() and time.time() - t0 < self.args.wait_quiet_max:
            log(f"waiting for load average {load1():.1f} to drop under {cores()} cores ...")
            time.sleep(10)

    def run_once(self, beans, phase, physics):
        a = self.args
        self.wait_for_others()
        self.wait_quiet()
        rec = {"beans": beans, "phase": phase, "physics": physics, "load1_before": load1(),
               "top_before": top_processes()}
        rec["noisy"] = is_noisy(rec["load1_before"], cores())
        mode = "windowed" if a.windowed else "headless"
        rec["mode"] = mode
        env = dict(os.environ, COFFEEVISUAL_HEADLESS="0" if a.windowed else "1",
                   COFFEEVISUAL_BEANS=str(beans), COFFEEVISUAL_BENCH=str(a.secs),
                   COFFEEVISUAL_BENCH_PHASE=phase, COFFEEVISUAL_PHYSICS=physics)
        lines, ticks, phys = [], [], []
        state = {"last_out": time.time(), "tick_at": None}
        self.child = p = subprocess.Popen([self.binary], env=env, cwd=ROOT, text=True,
                                          stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)

        def reader():
            for line in p.stdout:
                state["last_out"] = time.time()
                lines.append(line)
                if line.startswith("BENCH_TICK"):
                    state["tick_at"] = time.time()
                    ticks.append(parse_tick(line))
                elif line.startswith("PHYS_TICK"):
                    phys.append(parse_phys_tick(line))
        threading.Thread(target=reader, daemon=True).start()

        t0 = time.time()
        peak, peak_fp, gpus, trip = 0, 0, [], None
        cpu_first, cpu_last = None, None  # (wall, cpu seconds) once ticking
        limit = a.secs + 30
        kernel_peak = None
        while not self.stop:
            time.sleep(1)
            kernel_peak = reap(p)
            if p.returncode is not None:
                break
            now = time.time()
            rss = rss_bytes(p.pid)
            peak = max(peak, rss or 0)
            fp = footprint_bytes(p.pid)
            peak_fp = max(peak_fp, fp or 0)
            if state["tick_at"]:
                c = cpu_seconds(p.pid)
                if c is not None:
                    cpu_first = cpu_first or (now, c)
                    if cpu_last is None or c > cpu_last[1]:  # ps can glitch while exiting
                        cpu_last = (now, c)
                g = gpu_percent()
                if g is not None:
                    gpus.append(g)
            trip = watchdog_verdict(
                footprint_bytes=fp, max_footprint=a.max_footprint_bytes,
                pressure=memory_pressure_level(), free_pct=free_memory_percent(),
                since_output=now - state["last_out"], max_frame_ms=(ticks[-1] or {}).get("max_ms") if ticks else None,
                elapsed=now - t0, limit=limit, free_gb=free_disk_gb(ROOT), min_free_gb=a.min_disk_gb,
                started_ticks=bool(ticks))
            if trip:
                log(f"WATCHDOG: killing app: {trip}")
                break
        if p.returncode is None:
            p.kill()
            kernel_peak = reap(p, block=True)
        time.sleep(0.2)  # let the reader drain
        rec["tripped"] = trip
        peak = max(peak, kernel_peak or 0)
        rec["peak_rss_mb"] = round(peak / 2**20) if peak else None
        rec["peak_footprint_mb"] = round(peak_fp / 2**20) if peak_fp else None
        if cpu_first and cpu_last and cpu_last[0] > cpu_first[0]:
            rec["cpu_pct"] = round(100 * (cpu_last[1] - cpu_first[1]) / (cpu_last[0] - cpu_first[0]), 1)
        rec["gpu_pct"] = round(sum(gpus) / len(gpus), 1) if gpus else None
        rec["stability"] = worst_phys(phys)
        summary = next((s for s in map(parse_summary, lines) if s), None)
        if summary:
            for k in ("avg_fps", "low1_fps", "avg_ms", "max_ms", "animate_ms", "physics_ms"):
                rec[k] = summary.get(k)
        elif not trip and not self.stop:
            rec["tripped"] = f"no BENCH_SUMMARY (exit code {p.returncode})"
        return rec

    def run_point(self, beans, phase, physics):
        runs = []
        for i in range(self.args.repeat):
            if self.stop:
                break
            if runs:
                self.sleep(self.args.cooldown)
            log(f"run: physics={physics} phase={phase} beans={beans} ({i + 1}/{self.args.repeat})")
            r = self.run_once(beans, phase, physics)
            runs.append(r)
            if r["tripped"]:
                break
        return aggregate(runs) if runs else None

    def sleep(self, secs):
        end = time.time() + secs
        while time.time() < end and not self.stop:
            time.sleep(min(0.5, end - time.time()))


def build(args):
    free = free_disk_gb(ROOT)
    if free < args.min_disk_gb:
        raise SystemExit(f"free disk {free:.1f} GB is under {args.min_disk_gb:g} GB; not building")
    cmd = ["cargo", "build", "--manifest-path", os.path.join(ROOT, "Cargo.toml")]
    if args.release:
        cmd.append("--release")
    if args.features:
        cmd += ["--features", args.features]
    log("building: " + " ".join(cmd) + (f"  (CARGO_TARGET_DIR={os.environ['CARGO_TARGET_DIR']})"
                                        if "CARGO_TARGET_DIR" in os.environ else ""))
    if subprocess.run(cmd, cwd=ROOT).returncode != 0:
        raise SystemExit("cargo build failed")
    target = os.environ.get("CARGO_TARGET_DIR") or os.path.join(ROOT, "target")
    built = os.path.join(target, "release" if args.release else "debug", APP)
    if not os.path.isfile(built):
        raise SystemExit(f"built binary not found: {built}")
    # Run a private copy: another task's cargo build into a shared target dir
    # must not swap the binary under a run, and this measures what was built now.
    tmp = tempfile.mkdtemp(prefix="coffeevisual-bench-")
    atexit.register(shutil.rmtree, tmp, True)
    copy = os.path.join(tmp, APP)
    shutil.copy2(built, copy)
    return copy


def parse_args(argv=None):
    p = argparse.ArgumentParser(
        description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter,
        epilog="""Safety: one app at a time (waits for any other coffee_visual, such as another
task's run). A watchdog polls every second and kills the app if its memory
footprint (not RSS: it includes GPU memory) passes --max-footprint, macOS memory
pressure reaches critical, whole-machine free memory falls under 8%, no output
arrives for 5 s, a frame
takes over 2 s, or a run passes secs + 30 s. A ladder stops climbing once the
1%-low fps falls under --min-fps. Free disk under --min-disk (GB) stops the build
and the runs. Ctrl-C kills the app and exits.

Rows are marked "noisy" when the 1-minute load average before the run was over
the core count; --wait-quiet waits (up to --wait-quiet-max s) for it to drop.

Exit status: 1 when --baseline is given and any row's 1%-low fps dropped by more
than --fail-over percent, 2 when a run was tripped by the watchdog, else 0.""")
    p.add_argument("--beans", default="300,1000,3000", help="bean counts, comma-separated, run in rising order (default 300,1000,3000)")
    p.add_argument("--phases", default="cool,drop,charge", help="bench phases: cool, drop, charge (default all three)")
    p.add_argument("--physics", default="custom", help="COFFEEVISUAL_PHYSICS values, e.g. custom,off")
    p.add_argument("--secs", type=float, default=20, help="seconds measured per run (default 20)")
    p.add_argument("--repeat", type=int, default=1, help="runs per point; the median is reported (default 1)")
    p.add_argument("--windowed", action="store_true", help="force COFFEEVISUAL_HEADLESS=0 (opens a window: only for a deliberate short comparison; default is headless, no window)")
    p.add_argument("--release", action="store_true", help="build and run with --release (default: dev profile)")
    p.add_argument("--features", help="cargo --features passthrough")
    p.add_argument("--out", help="result JSON (default bench-results/<timestamp>.json)")
    p.add_argument("--baseline", help="compare against this result JSON and print %% change per row")
    p.add_argument("--fail-over", type=float, default=10, metavar="PCT", help="with --baseline, exit 1 if any row's 1%%-low fps drops by more than PCT (default 10)")
    p.add_argument("--save-baseline", metavar="FILE", help="also write the results to FILE as a baseline")
    p.add_argument("--max-footprint", "--max-rss", default="4G", dest="max_footprint",
                   help="kill the app above this physical memory footprint, GPU memory included "
                        "(what macOS memory pressure counts; default 4G; --max-rss is the old name)")
    p.add_argument("--min-fps", type=float, default=10, help="stop climbing a ladder when 1%%-low fps falls under this (default 10)")
    p.add_argument("--cooldown", type=float, default=10, help="seconds to pause between runs (default 10)")
    p.add_argument("--min-disk", type=float, default=5, dest="min_disk_gb", metavar="GB", help="stop if free disk is under this many GB (default 5)")
    p.add_argument("--wait-quiet", action="store_true", help="before each run wait for the load average to drop under the core count")
    p.add_argument("--wait-quiet-max", type=float, default=120, help="cap for --wait-quiet in seconds (default 120)")
    p.add_argument("--wait-others", type=float, default=1800, help="how long to wait for another coffee_visual to finish before giving up (default 1800 s)")
    a = p.parse_args(argv)
    a.beans_list = parse_int_list(a.beans, "beans")
    a.phase_list = [x.strip() for x in a.phases.split(",") if x.strip()]
    a.physics_list = [x.strip() for x in a.physics.split(",") if x.strip()]
    for ph in a.phase_list:
        if ph not in ("cool", "drop", "charge"):
            p.error(f"unknown phase {ph!r} (cool, drop, charge)")
    for ph in a.physics_list:
        if ph not in ("custom", "off"):
            p.error(f"unknown physics {ph!r} (custom, off)")
    if a.secs <= 0 or a.repeat < 1:
        p.error("--secs must be positive and --repeat at least 1")
    try:
        a.max_footprint_bytes = parse_size(a.max_footprint)
    except ValueError as e:
        p.error(str(e))
    return a


def load_results(path):
    try:
        with open(path) as f:
            data = json.load(f)
        return data["rows"]
    except (OSError, ValueError, KeyError) as e:
        raise SystemExit(f"cannot read results file {path}: {e}")


def main(argv=None):
    args = parse_args(argv)
    baseline = load_results(args.baseline) if args.baseline else None

    lock = open(LOCK_PATH, "w")
    try:
        fcntl.flock(lock, fcntl.LOCK_EX | fcntl.LOCK_NB)
    except OSError:
        raise SystemExit("another bench.py is running; not starting a second")

    binary = build(args)
    runner = Runner(args, binary)

    def on_signal(signum, _frame):
        runner.stop = True
        runner.kill_child()
        log("interrupted; app killed")
        sys.exit(130)
    signal.signal(signal.SIGINT, on_signal)
    signal.signal(signal.SIGTERM, on_signal)
    atexit.register(runner.kill_child)

    rows, tripped = [], False
    for physics in args.physics_list:
        for phase in args.phase_list:
            first = True
            for beans in args.beans_list:
                if free_disk_gb(ROOT) < args.min_disk_gb:
                    log("free disk too low; stopping")
                    break
                if not first:
                    runner.sleep(args.cooldown)
                first = False
                row = runner.run_point(beans, phase, physics)
                if row is None:
                    break
                rows.append(row)
                log(f"  -> avg {fmt(row.get('avg_fps'))} fps, 1%-low {fmt(row.get('low1_fps'))} fps, "
                    f"footprint {fmt(row.get('peak_footprint_mb'), 0)} MB (RSS {fmt(row.get('peak_rss_mb'), 0)} MB)" + (f", TRIPPED: {row['tripped']}" if row["tripped"] else ""))
                if row["tripped"]:
                    tripped = True
                    break
                if row.get("low1_fps") is not None and row["low1_fps"] < args.min_fps:
                    log(f"  1%-low fps under {args.min_fps:g}; not climbing further for {physics}/{phase}")
                    break

    result = {
        "meta": {"mode": "windowed" if args.windowed else "headless", "time": datetime.datetime.now().astimezone().isoformat(timespec="seconds"),
                 **git_info(), "profile": "release" if args.release else "dev",
                 "features": args.features, "secs": args.secs, "repeat": args.repeat,
                 "cores": cores(), "host": os.uname().machine, "max_footprint": args.max_footprint},
        "rows": rows,
    }
    out = args.out or os.path.join(ROOT, "bench-results", datetime.datetime.now().strftime("%Y%m%d-%H%M%S") + ".json")
    os.makedirs(os.path.dirname(os.path.abspath(out)), exist_ok=True)
    for path in filter(None, [out, args.save_baseline]):
        os.makedirs(os.path.dirname(os.path.abspath(path)), exist_ok=True)
        with open(path, "w") as f:
            json.dump(result, f, indent=2)
            f.write("\n")
    meta = result["meta"]
    print(f"\nCommit {meta['commit']}{' (dirty)' if meta['dirty'] else ''}, {meta['profile']} profile, "
          f"{meta['mode']}, {args.secs:g} s runs x{args.repeat}, results: {out}\n")
    print(markdown_table(rows))
    code = 2 if tripped else 0
    if baseline is not None:
        comps = compare_rows(rows, baseline, args.fail_over)
        print(f"\nComparison with {args.baseline} (regression = 1%-low fps down more than {args.fail_over:g}%):\n")
        print(comparison_table(comps, args.fail_over))
        bad = [c for c in comps if c["regression"]]
        if bad:
            print(f"\n{len(bad)} regression(s) over {args.fail_over:g}%.")
            code = 1
        else:
            print("\nNo regressions.")
    return code


if __name__ == "__main__":
    sys.exit(main())
