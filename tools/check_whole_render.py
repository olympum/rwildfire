"""Check repeatability through the pinned production Java CPU renderer."""

import argparse
import collections
import concurrent.futures
import signal
import threading
import json
import math
import os
import platform
import re
import shutil
from pathlib import Path
import struct
import subprocess
import sys
import tempfile
import zlib

import oracle
from solid_batch_trace import compile_trace_raster


WIDTH, HEIGHT, QUALITY, SEED = 160, 120, 20, 741103597
AA_AMOUNT, AA_RADIUS = 0.25, 0.5
SCENES = ("TINA0010", "TINA0012")


class _SubprocessTracker:
    """Track active child processes so pool abort or Ctrl-C terminates and reaps them promptly."""

    def __init__(self):
        self._lock = threading.Lock()
        self._procs = set()
        self._aborted = False

    def run(self, args, *, cwd=None, check=False, timeout=None,
            stdout=None, stderr=None, capture_output=False, text=False):
        if capture_output:
            stdout = subprocess.PIPE
            stderr = subprocess.PIPE
        kwargs = {"cwd": cwd, "stdout": stdout, "stderr": stderr, "text": text}
        if os.name == "posix":
            kwargs["start_new_session"] = True
        with self._lock:
            if self._aborted:
                raise oracle.OracleError("execution aborted")
            proc = subprocess.Popen(args, **kwargs)
            self._procs.add(proc)
        try:
            out, err = proc.communicate(timeout=timeout)
        except subprocess.TimeoutExpired:
            self._kill_proc(proc)
            proc.communicate()
            raise
        except BaseException:
            self._kill_proc(proc)
            try:
                proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                pass
            raise
        finally:
            with self._lock:
                self._procs.discard(proc)
        res = subprocess.CompletedProcess(args, proc.returncode, out, err)
        if check and res.returncode != 0:
            raise subprocess.CalledProcessError(res.returncode, args, output=out, stderr=err)
        return res

    @staticmethod
    def _kill_proc(proc):
        if proc.poll() is not None:
            return
        try:
            if os.name == "posix":
                os.killpg(proc.pid, signal.SIGTERM)
            else:
                proc.terminate()
        except OSError:
            pass
        try:
            proc.wait(timeout=1.0)
            return
        except subprocess.TimeoutExpired:
            pass
        try:
            if os.name == "posix":
                os.killpg(proc.pid, signal.SIGKILL)
            else:
                proc.kill()
        except OSError:
            pass

    def abort_all(self):
        with self._lock:
            self._aborted = True
            procs = list(self._procs)
        for proc in procs:
            self._kill_proc(proc)
        for proc in procs:
            try:
                proc.wait(timeout=5)
            except (OSError, subprocess.TimeoutExpired):
                pass


_TRACKER = _SubprocessTracker()


def _run_cmd(*args, **kwargs):
    return _TRACKER.run(*args, **kwargs)


def _worker_count():
    raw = os.environ.get("RWILDFIRE_PARITY_JOBS")
    if raw:
        return max(1, int(raw))
    return max(1, min(4, os.cpu_count() or 2))


def _run_pool(tasks, workers, *, on_abort=None):
    """Execute callables concurrently, terminating active children promptly on failure or interrupt."""
    results = {}
    pool = concurrent.futures.ThreadPoolExecutor(max_workers=workers)
    try:
        fut_to_key = {pool.submit(fn): key for key, fn in tasks}
        for fut in concurrent.futures.as_completed(fut_to_key):
            results[fut_to_key[fut]] = fut.result()
    except BaseException:
        _TRACKER.abort_all()
        if on_abort is not None:
            on_abort()
        pool.shutdown(wait=True, cancel_futures=True)
        raise
    pool.shutdown(wait=True)
    return results


class _JavaProbeWorker:
    """Persistent WholeRenderProbe --server JVM with its own isolated user.home and stderr log."""

    def __init__(self, java, runtime_cp, home_dir, log_path):
        self.home_dir = home_dir
        self.log_path = log_path
        self.alive = True
        self._log_file = log_path.open("wb")
        popen_kwargs = {
            "stdin": subprocess.PIPE,
            "stdout": subprocess.PIPE,
            "stderr": self._log_file,
            "cwd": oracle.ROOT,
            "text": True,
            "encoding": "utf-8",
            "bufsize": 1,
        }
        if os.name == "posix":
            popen_kwargs["start_new_session"] = True
        try:
            self._proc = subprocess.Popen(
                [java, "-Djava.awt.headless=true", f"-Duser.home={home_dir}",
                 "-cp", runtime_cp, "WholeRenderProbe", "--server"],
                **popen_kwargs,
            )
        except BaseException:
            self._log_file.close()
            raise

    def _kill_proc(self):
        try:
            if os.name == "posix":
                os.killpg(self._proc.pid, signal.SIGKILL)
            else:
                self._proc.kill()
        except OSError:
            pass

    def _log_tail(self):
        try:
            self._log_file.flush()
            lines = self.log_path.read_text(encoding="utf-8", errors="replace").splitlines()
            return " | ".join(lines[-8:])
        except OSError:
            return ""

    def run(self, args, *, timeout=120):
        payload = "\t".join(args) + "\n"
        done_lock = threading.Lock()
        done = False
        timed_out = False

        def _on_timeout():
            nonlocal timed_out
            with done_lock:
                if done:
                    return
                timed_out = True
                self.alive = False
                self._kill_proc()

        timer = threading.Timer(timeout, _on_timeout)
        timer.start()
        try:
            self._proc.stdin.write(payload)
            self._proc.stdin.flush()
            reply = self._proc.stdout.readline()
        except (OSError, UnicodeDecodeError) as exc:
            self.alive = False
            raise oracle.OracleError(f"WholeRenderProbe server I/O error: {exc} ({self._log_tail()})") from exc
        finally:
            with done_lock:
                done = True
            timer.cancel()

        if timed_out:
            self.alive = False
            raise oracle.OracleError(f"WholeRenderProbe server timed out after {timeout}s ({self._log_tail()})")
        if not reply:
            self.alive = False
            rc = self._proc.poll()
            raise oracle.OracleError(f"WholeRenderProbe server exited unexpectedly (rc={rc}): {self._log_tail()}")
        if not reply.endswith("\n"):
            self.alive = False
            rc = self._proc.poll()
            raise oracle.OracleError(
                f"WholeRenderProbe server truncated response {reply!r} (rc={rc}): {self._log_tail()}"
            )
        status = reply.rstrip("\r\n")
        if status == "OK":
            return
        if status.startswith("ERR\t"):
            self.alive = False
            raise oracle.OracleError(f"WholeRenderProbe failed: {status[4:]} ({self._log_tail()})")
        self.alive = False
        raise oracle.OracleError(f"WholeRenderProbe server protocol error: {status!r} ({self._log_tail()})")

    def close(self, *, check_clean_exit=False):
        was_alive = self.alive
        self.alive = False
        rc = None
        try:
            if self._proc.stdin and not self._proc.stdin.closed:
                self._proc.stdin.close()
        except OSError:
            pass
        try:
            rc = self._proc.wait(timeout=5)
        except subprocess.TimeoutExpired:
            self._kill_proc()
            try:
                rc = self._proc.wait(timeout=5)
            except subprocess.TimeoutExpired:
                pass
        finally:
            try:
                if self._proc.stdout and not self._proc.stdout.closed:
                    self._proc.stdout.close()
            except OSError:
                pass
            tail = self._log_tail() if (check_clean_exit and was_alive and rc != 0) else ""
            try:
                self._log_file.close()
            except OSError:
                pass
        if check_clean_exit and was_alive and rc != 0:
            raise oracle.OracleError(f"WholeRenderProbe server exited with status {rc} on teardown ({tail})")


class _JavaProbePool:
    """Paired pools ('a' and 'b') of persistent WholeRenderProbe --server JVMs.

    Every A/B repeat comparison routes 'a' to pool 'a' and 'b' to pool 'b', guaranteeing
    that repeatability checks always compare two independent OS JVM processes with separate
    isolated user.home directories while eliminating repeated JVM cold-start overhead.
    """

    def __init__(self, java, runtime_cp, work, max_per_slot):
        self.java = java
        self.runtime_cp = runtime_cp
        self.work = work
        self.max_per_slot = max(1, max_per_slot)
        self._lock = threading.Lock()
        self._cond = threading.Condition(self._lock)
        self._idle = {"a": collections.deque(), "b": collections.deque()}
        self._spawned = {"a": 0, "b": 0}
        self._seq = {"a": 0, "b": 0}
        self._workers = []
        self._single_seq = 0
        self._closed = False

    def __enter__(self):
        return self

    def __exit__(self, exc_type, exc, tb):
        self.close(check_clean_exit=(exc_type is None))

    def _acquire(self, slot):
        spawn_idx = None
        with self._cond:
            while True:
                if self._closed:
                    raise oracle.OracleError("WholeRenderProbe pool is closed")
                if self._idle[slot]:
                    return self._idle[slot].popleft()
                if self._spawned[slot] < self.max_per_slot:
                    self._spawned[slot] += 1
                    self._seq[slot] += 1
                    spawn_idx = self._seq[slot]
                    break
                self._cond.wait()
        home = self.work / f"jvm-server-{slot}-{spawn_idx}.home"
        home.mkdir()
        log_path = self.work / f"jvm-server-{slot}-{spawn_idx}.err"
        try:
            worker = _JavaProbeWorker(self.java, self.runtime_cp, home, log_path)
        except BaseException:
            with self._cond:
                self._spawned[slot] -= 1
                self._cond.notify_all()
            raise
        with self._cond:
            if self._closed:
                self._spawned[slot] -= 1
                self._cond.notify_all()
                worker.close()
                raise oracle.OracleError("WholeRenderProbe pool is closed")
            self._workers.append(worker)
        return worker

    def run_single(self, args, *, timeout=120, cwd=None):
        with self._lock:
            self._single_seq += 1
            seq = self._single_seq
        home = self.work / f"jvm-single-{seq}.home"
        home.mkdir()
        log_path = self.work / f"jvm-single-{seq}.log"
        with log_path.open("wb") as log:
            res = _run_cmd(
                [self.java, "-Djava.awt.headless=true", f"-Duser.home={home}",
                 "-cp", self.runtime_cp, "WholeRenderProbe", *args],
                cwd=cwd or oracle.ROOT,
                stdout=log,
                stderr=subprocess.STDOUT,
                timeout=timeout,
            )
        if res.returncode != 0:
            tail = log_path.read_text(encoding="utf-8", errors="replace").splitlines()[-8:]
            raise oracle.OracleError(f"WholeRenderProbe failed ({res.returncode}): {' | '.join(tail)}")

    def run(self, args, *, slot="a", timeout=120, cwd=None):
        if slot not in ("a", "b"):
            raise ValueError(f"invalid JVM pool slot: {slot!r}")
        str_args = [str(a) for a in args]
        if cwd is not None or any(any(ch in a for ch in "\t\r\n") for a in str_args):
            self.run_single(str_args, timeout=timeout, cwd=cwd)
            return
        worker = self._acquire(slot)
        try:
            worker.run(str_args, timeout=timeout)
        finally:
            retire = False
            with self._cond:
                if worker.alive and not self._closed:
                    self._idle[slot].append(worker)
                else:
                    self._spawned[slot] -= 1
                    retire = True
                self._cond.notify_all()
            if retire:
                worker.close()

    def close(self, *, check_clean_exit=False):
        with self._cond:
            self._closed = True
            workers = list(self._workers)
            self._workers.clear()
            self._idle["a"].clear()
            self._idle["b"].clear()
            self._cond.notify_all()
        first_err = None
        for worker in workers:
            try:
                worker.close(check_clean_exit=check_clean_exit)
            except BaseException as exc:
                if first_err is None:
                    first_err = exc
        if first_err is not None:
            raise first_err


def _build_rust_examples(work, *, include_solid=True):
    examples = ["capture_whole_render"]
    if include_solid:
        examples.extend([
            "replay_solid_pixels",
            "check_direct_solid_geometry",
            "replay_java_solid_batches",
            "check_java_solid_shading",
        ])
    cmd = ["cargo", "build", "--locked", "--release", "--message-format=json-render-diagnostics",
           "-p", "rwildfire-cpu"]
    for ex in examples:
        cmd.extend(["--example", ex])
    proc = _run_cmd(cmd, cwd=oracle.ROOT, check=True, timeout=600,
                    capture_output=True, text=True)
    found = {}
    for line in proc.stdout.splitlines():
        if not line.startswith("{"):
            continue
        msg = json.loads(line)
        if msg.get("reason") == "compiler-artifact" and msg.get("executable"):
            name = msg.get("target", {}).get("name")
            if name in examples:
                found[name] = Path(msg["executable"]).resolve()
    missing = [ex for ex in examples if ex not in found]
    if missing:
        raise oracle.OracleError(f"cargo build did not report executable paths for: {', '.join(missing)}")
    bin_dir = (work / "bin").resolve()
    bin_dir.mkdir(exist_ok=True)
    copied = {}
    for name, src in found.items():
        dst = bin_dir / src.name
        shutil.copy2(src, dst)
        copied[name] = dst
    return copied


def read_capture(prefix, quality, layers=1, oversample=1, radius=1, channels=3, *, hits_per_sample=1, expected_border=None):
    raster = prefix.with_suffix(".raster").read_bytes()
    rgb = prefix.with_suffix(".rgba" if channels == 4 else ".rgb").read_bytes()
    border = (3 * oversample + 1) // 2 if radius == 1 else 0
    if expected_border is not None:
        border = expected_border
    w, h = WIDTH * oversample + 2 * border, HEIGHT * oversample + 2 * border
    if len(raster) != 8 + 16 * w * h or raster[:8] != struct.pack(">II", w, h):
        raise oracle.OracleError(f"{prefix.name}: invalid padded raster layout")
    if len(rgb) != channels * WIDTH * HEIGHT or not any(rgb):
        raise oracle.OracleError(f"{prefix.name}: invalid or black decoded image")
    if channels == 4 and (not any(a == 0 for a in rgb[3::4]) or not any(0 < a < 255 for a in rgb[3::4])):
        raise oracle.OracleError(f"{prefix.name}: expected clear and semitransparent pixels")
    hits = 0
    for count, r, g, b in struct.iter_unpack(">ifff", memoryview(raster)[8:]):
        if count < 0 or not all(math.isfinite(c) for c in (r, g, b)):
            raise oracle.OracleError(f"{prefix.name}: invalid raster bin")
        hits += count
    budget = (w * h * quality + oversample // 2) // oversample
    budget += (-budget) % layers
    hit_limit = budget * hits_per_sample
    if not 0 < hits <= hit_limit:
        raise oracle.OracleError(f"{prefix.name}: invalid hit count {hits} for limit {hit_limit}")
    return raster, rgb, hits, budget


def compare(reference, candidate, label, channels=3):
    for index, description in ((0, "padded raster"), (1, "decoded RGBA" if channels == 4 else "decoded RGB")):
        if reference[index] != candidate[index]:
            start, stride, width = (8, 16, struct.unpack_from(">I", reference[0])[0]) if index == 0 else (0, channels, WIDTH)
            a, b = reference[index], candidate[index]
            first = next(i for i in range(start, len(a), stride) if a[i:i + stride] != b[i:i + stride])
            y, x = divmod((first - start) // stride, width)
            raise oracle.OracleError(f"{label}: {description} mismatch at ({x}, {y})")


def write_backdrop(path, width, height, rgba=False):
    def chunk(kind, data):
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))

    rows = b"".join(b"\0" + bytes(c for x in range(width) for c in (
        ((128 if rgba else 17) + 41 * x + 13 * y) % 256, (53 + 5 * x + 29 * y) % 256, (191 + 11 * x + 37 * y) % 256,
    ) + (([22, 0, 1, 127, 255, 254][(x + y) % 6],) if rgba else ())) for y in range(height))
    path.write_bytes(b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 6 if rgba else 2, 0, 0, 0))
                     + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def check_background_cellular(probe_pool, work, capture_bin, *, spacefold=False):
    text = (oracle.ROOT / "fixtures/background-swirl.flame").read_text(encoding="utf-8")
    anchor = ' waves22_fx_priority="-1"'
    if text.count(anchor) != 1:
        raise oracle.OracleError("expected one enforced-pre Waves22 background")
    fields = (' wfield_type="CELLULAR_NOISE" wfield_input="AFFINE" '
              'wfield_var_amount_intensity="0.5" wfield_noise_seed="1338" '
              'wfield_noise_frequency="7.02" wfield_cell_noise_return_type="DISTANCE2" '
              'wfield_cell_noise_dist_function="EUCLIDIAN"')
    name = "background-spacefold" if spacefold else "background-cellular"
    if spacefold:
        text, count = re.subn(r' swirl3D_wf(?:_\w+)?="[^"]*"(?=[^\n]* waves22=)', '', text)
        if count == 0:
            raise oracle.OracleError("expected swirl on Waves22 background")
        text = text.replace(anchor, anchor + ' dc_spacefold="0.54" dc_spacefold_time="8412.7" '
                            'dc_spacefold_zoom="2.5" dc_spacefold_Gradient="1" dc_spacefold_ColorOnly="0"')
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    captures = {}
    for tag in ("a", "b", "unweighted"):
        scene = work / f"{name}-{tag}.flame"
        scene.write_text(text.replace(anchor, anchor + fields) if tag != "unweighted" else text, encoding="utf-8")
        prefix = scene.with_suffix("")
        probe_pool.run([str(scene), str(prefix), *args], slot="b" if tag == "b" else "a")
        captures[tag] = read_capture(prefix, QUALITY, oversample=2, channels=4)
    prefix = work / f"{name}-rust"
    subprocess.run([str(capture_bin), str(work / f"{name}-a.flame"), str(prefix), *args],
                   cwd=oracle.ROOT, check=True, timeout=120)
    candidate = read_capture(prefix, QUALITY, oversample=2, channels=4)
    compare(captures["a"], captures["b"], f"{name} Java repeat", channels=4)
    compare(captures["a"], candidate, f"{name} Rust", channels=4)
    if captures["a"][0] != captures["unweighted"][0] or captures["a"][1] == captures["unweighted"][1]:
        raise oracle.OracleError("background cellular weight must change RGBA but not the orbit raster")
    return {"hits": candidate[2], "raster_sha256": oracle.sha256_file(prefix.with_suffix(".raster")),
            "rgba_sha256": oracle.sha256_file(prefix.with_suffix(".rgba"))}


def check_null_chaos(java, runtime_cp, work, capture_bin, *, layered=False):
    if layered:
        name, fixture, layers = "layered-null-chaos", "layer-rounds", 3
        anchor = 'coefs="0.58 0.14 -0.14 0.58 -0.22 -0.09"'
        replacement = anchor + ' chaos="0 0"'
    else:
        name, fixture, layers = "null-chaos", "chaos-transitions", 1
        anchor, replacement = 'chaos="0.5 0.15 1.6"', 'chaos="0 0 0"'
    text = (oracle.ROOT / f"fixtures/{fixture}.flame").read_text(encoding="utf-8")
    if text.count(anchor) != 1:
        raise oracle.OracleError(f"{name}: expected one xform anchor for null-transition control")
    scene = work / f"{name}.flame"
    scene.write_text(text.replace(anchor, replacement), encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    captures = []
    for tag in ("a", "b"):
        prefix = work / f"{name}-{tag}"
        home = prefix.with_suffix(".home")
        home.mkdir()
        run = subprocess.run([java, "-Djava.awt.headless=true", f"-Duser.home={home}", "-cp", runtime_cp,
                              "WholeRenderProbe", str(scene), str(prefix), *args],
                             cwd=oracle.ROOT, check=True, timeout=120, capture_output=True)
        if b"INVALID FLAME" not in run.stdout.splitlines():
            raise oracle.OracleError(f"{name}: did not reach the native iteration error cap")
        captures.append(read_capture(prefix, QUALITY, layers=layers))
    prefix = work / f"{name}-rust"
    subprocess.run([str(capture_bin), str(scene), str(prefix), *args],
                   cwd=oracle.ROOT, check=True, timeout=120)
    candidate = read_capture(prefix, QUALITY, layers=layers)
    compare(captures[0], captures[1], f"{name} Java repeat")
    compare(captures[0], candidate, f"{name} Rust")
    return {"hits": candidate[2], "raster_sha256": oracle.sha256_file(prefix.with_suffix(".raster")),
            "rgb_sha256": oracle.sha256_file(prefix.with_suffix(".rgb"))}



def check_ordinary_generalization(probe_pool, work, capture_bin):
    """Verify ordinary-flame mod_*, subflame_wf, enforced fx_priority="1", and lifted solid variations."""
    base_wl = (oracle.ROOT / "fixtures/white-level.flame").read_text(encoding="utf-8")
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]

    def run_pair(tag, flame_text, oversample=3, radius=0):
        scene = work / f"ord-gen-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"ord-gen-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=oversample, radius=radius))
        compare(j_caps[0], j_caps[1], f"ord-gen {tag} Java repeat")
        rpref = work / f"ord-gen-{tag}-rust"
        subprocess.run([str(capture_bin), str(scene), str(rpref), *args],
                       cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=oversample, radius=radius)
        compare(j_caps[0], rcap, f"ord-gen {tag} Rust")
        return j_caps[0], rpref

    # 1. Ordinary mod_gamma / mod_contrast / mod_saturation / mod_hue (incl. hue_speed) + pre-final p semantics.
    wl_base, _ = run_pair("wl-base", base_wl)
    wl_mod_text = base_wl.replace(
        'mod_gamma="0.0" mod_gamma_speed="0.0" mod_contrast="0.0" mod_contrast_speed="0.0" '
        'mod_saturation="0.0" mod_saturation_speed="0.0" mod_hue="0.0" mod_hue_speed="0.0"',
        'mod_gamma="0.65" mod_gamma_speed="0.2" mod_contrast="0.35" mod_contrast_speed="-0.15" '
        'mod_saturation="-0.25" mod_saturation_speed="0.1" mod_hue="0.18" mod_hue_speed="-0.3"',
        1,
    )
    if wl_mod_text == base_wl:
        raise oracle.OracleError("ord-gen: missing mod_* anchor in white-level.flame")
    wl_mod, wl_mod_pref = run_pair("wl-mod", wl_mod_text)
    if wl_mod[0] == wl_base[0] or wl_mod[1] == wl_base[1]:
        raise oracle.OracleError("ord-gen: active ordinary mod_* must change raster and RGB")

    wl_final_plain = base_wl.replace(
        "</flame>",
        '  <finalxform weight="0.0" color="0.85" symmetry="0.2" color_type="DIFFUSION" linear3D="1.0" coefs="1 0 0 1 0 0" />\n</flame>',
        1,
    )
    wl_final_mod = base_wl.replace(
        "</flame>",
        '  <finalxform weight="0.0" color="0.85" symmetry="0.2" color_type="DIFFUSION" mod_gamma="1.5" mod_contrast="0.8" '
        'mod_saturation="0.8" mod_hue="0.4" mod_hue_speed="-0.4" linear3D="1.0" coefs="1 0 0 1 0 0" />\n</flame>',
        1,
    )
    fp_cap, _ = run_pair("wl-final-plain", wl_final_plain)
    fm_cap, _ = run_pair("wl-final-mod", wl_final_mod)
    if fp_cap[0] == wl_base[0] or fp_cap[1] == wl_base[1]:
        raise oracle.OracleError("ord-gen: color-changing finalxform must change baseline raster and RGB")
    if fp_cap[0] != fm_cap[0] or fp_cap[1] != fm_cap[1]:
        raise oracle.OracleError("ord-gen: finalxform mod_* must not alter transformPlotColor(p)")

    # 2. Ordinary subflame_wf (CM_DIRECT).
    pal = "FF402020FF402040FF" * 85 + "FF4020"
    leaf_xml = (
        '<flame name="ord_leaf" version="JWildfire 9.20" size="64 64" center="0 0" scale="20" '
        'preserve_z="0" new_linear="1" oversample="1" filter="0.4" quality="1" background="0 0 0" '
        'brightness="4" gamma="4" gamma_threshold="0.01">\n'
        '  <xform weight="0.6" color="0.2" symmetry="0.0" linear3D="0.7" coefs="0.65 0.1 -0.1 0.65 0.25 0.1" />\n'
        '  <xform weight="0.4" color="0.8" symmetry="0.0" spherical3D="0.5" coefs="0.7 -0.1 0.1 0.7 -0.25 -0.1" />\n'
        f'  <palette count="256" format="RGB">{pal}</palette>\n'
        '</flame>'
    )
    leaf_hex = leaf_xml.encode("utf-8").hex().upper()
    tr_base, _ = run_pair("tr-base", base_tr)
    sf_direct = base_tr.replace(
        'linear3D="0.75"',
        f'linear3D="0.4" subflame_wf="0.6" subflame_wf_scale="0.8" subflame_wf_angle="18.0" '
        f'subflame_wf_offset_x="0.1" subflame_wf_color_mode="0" subflame_wf_flame="{leaf_hex}"',
        1,
    )
    sf_cap, sf_pref = run_pair("tr-subflame-direct", sf_direct)
    if sf_cap[0] == tr_base[0] or sf_cap[1] == tr_base[1]:
        raise oracle.OracleError("ord-gen: ordinary subflame_wf must change raster and RGB")

    # 3. Ordinary enforced fx_priority="1" + lifted variations (extrude, crackle, bwrands, dc_carpet3D, truchet_ae, parplot2d_wf).
    lifted_a = base_tr.replace(
        'linear3D="0.75"',
        'extrude="0.35" crackle="0.3" crackle_cellsize="0.6" bwrands="0.35" '
        'waves2="0.25" waves2_fx_priority="1" waves2_scalex="0.2" waves2_scaley="0.2" '
        'waves2_freqx="3.0" waves2_freqy="3.0" linear3D="0.75" linear3D_fx_priority="1"',
        1,
    )
    lifted_b = base_tr.replace(
        'linear3D="0.75"',
        'dc_carpet3D="0.4" truchet_ae="0.35" truchet_ae_seed="7" truchet_ae_step="0.5" '
        'parplot2d_wf="0.25" parplot2d_wf_preset_id="12" linear3D="0.5"',
        1,
    )
    la_cap, la_pref = run_pair("tr-lifted-a", lifted_a)
    lb_cap, lb_pref = run_pair("tr-lifted-b", lifted_b)
    if la_cap[0] == tr_base[0] or lb_cap[0] == tr_base[0]:
        raise oracle.OracleError("ord-gen: lifted ordinary variations must change raster")

    # 3b. Ordinary zero-weight blur3D xform affecting warm-up step 0 and chaos.
    zw_ord = base_tr.replace(
        '  <xform ',
        '  <xform weight="0.0" color="0.0" symmetry="0.0" blur3D="0.0" blur3D_fx_priority="0" coefs="1 0 0 1 0 0" />\n  <xform ',
        1,
    )
    zw_cap, zw_pref = run_pair("tr-zero-weight-blur3d", zw_ord)
    if zw_cap[0] == tr_base[0]:
        raise oracle.OracleError("ord-gen: ordinary zero-weight blur3D must change raster via warm-up")

    # 4. Fail-closed negative controls for ordinary scenes.
    for tag, bad_xml, diag in (
        ("sf-cm-nan", sf_direct.replace('subflame_wf_color_mode="0"', 'subflame_wf_color_mode="NaN"', 1),
         b"invalid subflame_wf_color_mode"),
        ("waves2-pre", lifted_a.replace('waves2_fx_priority="1"', 'waves2_fx_priority="-2"', 1),
         b"unsupported waves2 priority override"),
        ("extrude-wfield", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" extrude="0.4" linear3D="0.75"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("extrude-single-quote", base_tr.replace('linear3D="0.75"', "linear3D=\"0.75\" extrude='0.4'", 1),
         b"extrude requires canonical double-quoted attributes"),
        ("mod-nan", base_wl.replace('mod_gamma="0.0"', 'mod_gamma="NaN"', 1),
         b"mod_gamma"),
    ):
        src = work / f"ord-gen-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"ord-gen-bad-{tag}-rust"
        res = subprocess.run([str(capture_bin), str(src), str(rej), *args],
                             cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"ord-gen: must reject {tag} before writing output")

    print("ordinary generalization (mod_*, pre-final p, subflame_wf, fx_priority=1, lifted variations, zero-weight blur3D): "
          "Rust matches 2x Java across 7 positive controls; 5 invalid controls rejected", flush=True)
    return {
        "mod_rgb_sha256": oracle.sha256_file(wl_mod_pref.with_suffix(".rgb")),
        "subflame_rgb_sha256": oracle.sha256_file(sf_pref.with_suffix(".rgb")),
        "lifted_a_rgb_sha256": oracle.sha256_file(la_pref.with_suffix(".rgb")),
        "lifted_b_rgb_sha256": oracle.sha256_file(lb_pref.with_suffix(".rgb")),
        "zero_weight_blur3d_rgb_sha256": oracle.sha256_file(zw_pref.with_suffix(".rgb")),
    }


def check_indexed_and_nblur(probe_pool, work, capture_bin):
    """Verify multi-instance #N# indexed variations (ordinary & solid) and full nBlur parity."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, flame_text):
        scene = work / f"idx-nblur-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"idx-nblur-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0))
        compare(j_caps[0], j_caps[1], f"idx-nblur {tag} Java repeat")
        rpref = work / f"idx-nblur-{tag}-rust"
        subprocess.run([str(capture_bin), str(scene), str(rpref), *args],
                       cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=3, radius=0)
        compare(j_caps[0], rcap, f"idx-nblur {tag} Rust")
        return j_caps[0], rpref

    def run_solid(tag, flame_text):
        scene = work / f"idx-nblur-solid-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"idx-nblur-solid-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"idx-nblur solid {tag}: Java did not repeat")
        rpref = work / f"idx-nblur-solid-{tag}-rust"
        subprocess.run([str(capture_bin), str(scene), str(rpref), *args],
                       cwd=oracle.ROOT, check=True, timeout=120)
        rcap = tuple(rpref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if rcap != j_caps[0]:
            raise oracle.OracleError(f"idx-nblur solid {tag}: Rust solid raster or RGB differs from pinned Java")
        return j_caps[0], rpref

    # 1. Ordinary baseline vs multi-instance #N# (duplicate nBlur with 3000 edges, pos/neg stripes, exactCalc+hole0.99,
    #    duplicate pre_blur, duplicate stateful post_point_crop, duplicate waves2 with indexed fx_priority="1").
    tr_base, _ = run_ord("base", base_tr)
    multi_ord = base_tr.replace(
        'linear3D="0.75"',
        'pre_blur="0.08" pre_blur#1#="0.05" linear3D="0.4" '
        'nBlur="0.35" nBlur_numEdges="3000" nBlur_numStripes="5" nBlur_ratioStripes="1.4" '
        'nBlur#1#="0.25" nBlur#1#_numEdges="5" nBlur#1#_numStripes="-3" nBlur#1#_ratioStripes="0.6" '
        'nBlur#1#_exactCalc="1" nBlur#1#_ratioHole="0.99" '
        'waves2="0.15" waves2_scalex="0.2" waves2_scaley="0.2" waves2_freqx="2.0" waves2_freqy="2.0" '
        'waves2#1#="0.2" waves2#1#_fx_priority="1" waves2#1#_scalex="-0.15" waves2#1#_scaley="0.15" '
        'waves2#1#_freqx="3.0" waves2#1#_freqy="2.5" '
        'post_point_crop="1.0" post_point_crop_fx_priority="1" post_point_crop_x_offset="0.35" post_point_crop_x_width="0.2" post_point_crop_point_hide_enable="0" post_point_crop_point_crop_enable="1" '
        'post_point_crop#1#="1.0" post_point_crop#1#_fx_priority="1" post_point_crop#1#_y_offset="-0.3" post_point_crop#1#_y_width="0.25" post_point_crop#1#_point_hide_enable="0" post_point_crop#1#_point_crop_enable="1"',
        1,
    )
    if multi_ord == base_tr:
        raise oracle.OracleError("idx-nblur: missing linear3D anchor in translation-only.flame")
    multi_cap, multi_pref = run_ord("multi-ord", multi_ord)
    if multi_cap[0] == tr_base[0] or multi_cap[1] == tr_base[1]:
        raise oracle.OracleError("idx-nblur: multi-instance #N# + full nBlur must change raster and RGB")

    # 2. Ordinary nBlur primary-over-alias precedence + indexed nb_* fallback + indexed eclipse weighting field.
    nb_alt = base_tr.replace(
        'linear3D="0.75"',
        'wfield_type="VALUE_NOISE" wfield_var_param1_var_name="eclipse" wfield_var_param1_param_name="shift" '
        'wfield_var_param1_intensity="0.4" eclipse="0.25" eclipse_shift="0.2" eclipse#1#="0.2" eclipse#1#_shift="-0.3" '
        'nBlur="0.4" nBlur_numEdges="7" nb_numEdges="5" nb_numStripes="-2" nb_ratioStripes="1.5" '
        'nb_exactCalc="1" nb_ratioHole="0.5" nb_highlightEdges="0.8" nBlur#1#="0.25"',
        1,
    )
    nb_cap, nb_pref = run_ord("nb-alt", nb_alt)
    if nb_cap[0] == tr_base[0] or nb_cap[1] == tr_base[1]:
        raise oracle.OracleError("idx-nblur: nb_* alias nBlur + weighted indexed eclipse must change raster and RGB")

    # 3. Solid multi-instance #N# (post_mirror_wf + post_mirror_wf#1# + post_mirror_wf#2#).
    solid_base_xml = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    if solid_base_xml == base_solid:
        raise oracle.OracleError("idx-nblur: missing shadow type anchor in solid-waves22.flame")
    solid_base_cap, _ = run_solid("base", solid_base_xml)
    solid_idx_xml = solid_base_xml.replace(
        'linear3D="1"',
        'linear3D="1" post_mirror_wf="1.0" post_mirror_wf_fx_priority="1" post_mirror_wf_xaxis="1" post_mirror_wf_xshift="0.2" '
        'post_mirror_wf#1#="1.0" post_mirror_wf#1#_fx_priority="1" post_mirror_wf#1#_yaxis="1" post_mirror_wf#1#_yshift="-0.15" '
        'post_mirror_wf#2#="1.0" post_mirror_wf#2#_fx_priority="1" post_mirror_wf#2#_zaxis="1" post_mirror_wf#2#_zshift="0.1"',
        1,
    )
    if solid_idx_xml == solid_base_xml:
        raise oracle.OracleError("idx-nblur: missing linear3D anchor in solid-waves22.flame")
    solid_idx_cap, solid_idx_pref = run_solid("multi-mirror", solid_idx_xml)
    if any(a == b for a, b in zip(solid_idx_cap, solid_base_cap)):
        raise oracle.OracleError("idx-nblur: solid multi-instance #N# must change raster and RGB")

    # 4. Fail-closed negative controls (malformed #, orphans, reserved token, non-canonical quote, bounds).
    for tag, bad_xml, diag in (
        ("malformed-hash", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" linear3D#1="0.2"', 1),
         b"invalid indexed attribute name"),
        ("orphan-idx-param", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" nBlur#1#_numEdges="6"', 1),
         b"indexed attribute nBlur#1#_numEdges requires matching nBlur#1# variation"),
        ("orphan-idx-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" waves2#1#_fx_priority="1"', 1),
         b"indexed attribute waves2#1#_fx_priority requires matching waves2#1# variation"),
        ("reserved-token", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" linear3D__rwf_idx_1__="0.2"', 1),
         b"unsupported reserved attribute token"),
        ("non-canonical-quote", base_tr.replace('linear3D="0.75"', "linear3D=\"0.75\" linear3D#1#='0.2'", 1),
         b"indexed attribute requires canonical double-quoted syntax"),
        ("indexed-non-var", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" weight#1#="0.5"', 1),
         b"unsupported indexed xform attribute: weight#1#"),
        ("nblur-edges-cap", base_tr.replace('linear3D="0.75"', 'linear3D="0.5" nBlur="0.5" nBlur_numEdges="16385"', 1),
         b"16384 edges"),
        ("nblur-stripes-cap", base_tr.replace('linear3D="0.75"', 'linear3D="0.5" nBlur="0.5" nBlur_numStripes="1025"', 1),
         b"1024 stripes"),
        ("nb-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" nb_numEdges="6"', 1),
         b"nBlur parameters require a nBlur variation"),
        ("circle-bad-exact", base_tr.replace('linear3D="0.75"', 'linear3D="0.5" nBlur="0.5" nBlur_circumCircle="1" nBlur_exactCalc="bogus"', 1),
         b"invalid nBlur_exactCalc"),
        ("non-canonical-neighbor", base_tr.replace('linear3D="0.75"', "linear3D='0.75' linear3D#1#=\"0.2\"", 1),
         b"indexed attribute requires canonical double-quoted syntax"),
    ):
        src = work / f"idx-nblur-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"idx-nblur-bad-{tag}-rust"
        res = subprocess.run([str(capture_bin), str(src), str(rej), *args],
                             cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"idx-nblur: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("indexed #N# multi-instance and full nBlur: Rust matches 2x Java across 3 positive controls "
          "(ordinary multi-#N# + stripes/exactCalc/3000-edge nBlur, nb_* precedence + weighted indexed eclipse, solid multi-#N#); "
          "11 invalid controls rejected", flush=True)
    return {
        "multi_ord_rgb_sha256": oracle.sha256_file(multi_pref.with_suffix(".rgb")),
        "nb_alt_rgb_sha256": oracle.sha256_file(nb_pref.with_suffix(".rgb")),
        "solid_multi_rgb_sha256": oracle.sha256_file(solid_idx_pref.with_suffix(".rgb")),
    }


def check_ordinary_dof_and_vars(probe_pool, work, capture_bin):
    """Verify ordinary active camera DOF (legacy & new_dof across 5 shapes) and eCollide/wedge/epispiral."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, flame_text, hits_per_sample=1):
        scene = work / f"ord-dof-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"ord-dof-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0, hits_per_sample=hits_per_sample))
        compare(j_caps[0], j_caps[1], f"ord-dof {tag} Java repeat")
        rpref = work / f"ord-dof-{tag}-rust"
        subprocess.run([str(capture_bin), str(scene), str(rpref), *args],
                       cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=3, radius=0, hits_per_sample=hits_per_sample)
        compare(j_caps[0], rcap, f"ord-dof {tag} Rust")
        return j_caps[0], rpref

    def run_solid(tag, flame_text):
        scene = work / f"ord-dof-solid-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"ord-dof-solid-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"ord-dof solid {tag}: Java did not repeat")
        rpref = work / f"ord-dof-solid-{tag}-rust"
        subprocess.run([str(capture_bin), str(scene), str(rpref), *args],
                       cwd=oracle.ROOT, check=True, timeout=120)
        rcap = tuple(rpref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if rcap != j_caps[0]:
            raise oracle.OracleError(f"ord-dof solid {tag}: Rust solid raster or RGB differs from pinned Java")
        return j_caps[0], rpref

    # 1. Ordinary active camera DOF positive controls across all 5 shapes + legacy/new_dof + non-2 exponent
    #    + DOF-only 3D activation (zero pitch/yaw/persp/cam_pos) + active DOF with POINT symmetry.
    tr_base, _ = run_ord("base", base_tr)
    dof_only_base = base_tr.replace(' cam_pos_x="0.19" cam_pos_y="-0.11" cam_pos_z="0.21"', '', 1)
    dof_only_base_cap, _ = run_ord("dof-only-base", dof_only_base)
    dof_only_xml = dof_only_base.replace(
        'center="0 0"',
        'center="0 0" cam_dof="0.45" new_dof="1" cam_dof_area="0.05" cam_dof_exponent="2.0" cam_dof_fade="1.0"',
        1,
    )
    dof_only_cap, dof_only_pref = run_ord("dof-only-3d", dof_only_xml)
    if dof_only_cap[0] == dof_only_base_cap[0] or dof_only_cap[1] == dof_only_base_cap[1]:
        raise oracle.OracleError("ord-dof: DOF-only 3D activation must change raster and RGB")

    dof_sym_xml = dof_only_xml.replace(
        'center="0 0"',
        'center="0 0" post_symmetry_type="POINT" post_symmetry_order="3"',
        1,
    )
    dof_sym_cap, dof_sym_pref = run_ord("dof-point-sym", dof_sym_xml, hits_per_sample=4)
    if dof_sym_cap[0] == dof_only_cap[0] or dof_sym_cap[1] == dof_only_cap[1]:
        raise oracle.OracleError("ord-dof: active DOF + POINT symmetry must change raster and RGB")

    dof_base = base_tr.replace(
        'center="0 0"',
        'center="0 0" cam_pitch="0.35" cam_yaw="-0.25" cam_persp="0.25"',
        1,
    )
    if dof_base == base_tr:
        raise oracle.OracleError("ord-dof: missing center anchor in translation-only.flame")
    dof_no_blur, _ = run_ord("no-blur", dof_base)
    dof_caps = {
        "dof-only-3d": oracle.sha256_file(dof_only_pref.with_suffix(".rgb")),
        "dof-point-sym": oracle.sha256_file(dof_sym_pref.with_suffix(".rgb")),
    }
    for tag, attrs in (
        ("bubble-new", 'cam_dof="0.4" new_dof="1" cam_dof_shape="BUBBLE" cam_dof_area="0.15" cam_dof_exponent="3.368" cam_dof_scale="1.2" cam_dof_fade="1.0" cam_xfocus="0.1" cam_yfocus="-0.1" cam_zfocus="0.2"'),
        ("rect-legacy", 'cam_dof="0.45" new_dof="0" cam_zpos="2.5" cam_dof_shape="RECT" cam_dof_param1="0.67" cam_dof_rotate="35.0" cam_dof_scale="1.1" cam_dof_fade="0.0"'),
        ("cloverleaf", 'cam_dof="0.45" new_dof="1" cam_dof_shape="CLOVERLEAF" cam_dof_area="0.1" cam_dof_exponent="2.0" cam_dof_scale="1.1" cam_dof_rotate="-25.0" cam_dof_fade="0.0"'),
        ("sineblur", 'cam_dof="0.45" new_dof="1" cam_dof_shape="SINEBLUR" cam_dof_area="0.1" cam_dof_exponent="2.0" cam_dof_scale="1.1" cam_dof_fade="1.0" cam_dof_param1="1.4"'),
        ("nblur-dof", 'cam_dof="0.45" new_dof="1" cam_dof_shape="NBLUR" cam_dof_area="0.1" cam_dof_exponent="2.0" cam_dof_scale="1.1" cam_dof_rotate="20.0" cam_dof_fade="1.0" cam_dof_param1="5" cam_dof_param2="-2" cam_dof_param3="1.3" cam_dof_param4="0.2" cam_dof_param5="0"'),
    ):
        xml = dof_base.replace('cam_persp="0.25"', f'cam_persp="0.25" {attrs}', 1)
        cap, pref = run_ord(tag, xml)
        if cap[0] == dof_no_blur[0] or cap[1] == dof_no_blur[1]:
            raise oracle.OracleError(f"ord-dof {tag}: active DOF must change raster and RGB vs no-blur")
        dof_caps[tag] = oracle.sha256_file(pref.with_suffix(".rgb"))

    # 2. Ordinary eCollide (+ indexed #1# duplicate) + wedge + epispiral (with elliptic for java_log parity).
    vars_ord = base_tr.replace(
        'linear3D="0.75"',
        'eCollide="0.25" eCollide_num="5" eCollide_a="0.35" '
        'eCollide#1#="0.15" eCollide#1#_num="2" eCollide#1#_a="0.7" '
        'wedge="0.3" wedge_angle="1.2" wedge_hole="0.25" wedge_count="3" wedge_swirl="-0.4" '
        'epispiral="0.2" epispiral_n="50.0" epispiral_thickness="0.35" epispiral_holes="-0.5" '
        'elliptic="0.25"',
        1,
    )
    vars_ord_cap, vars_ord_pref = run_ord("vars-ord", vars_ord)
    if vars_ord_cap[0] == tr_base[0] or vars_ord_cap[1] == tr_base[1]:
        raise oracle.OracleError("ord-dof: eCollide/wedge/epispiral ordinary control must change raster and RGB")

    # 3. Solid eCollide + wedge + epispiral.
    solid_base_xml = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base_cap, _ = run_solid("base", solid_base_xml)
    solid_vars_xml = solid_base_xml.replace(
        'linear3D="1"',
        'linear3D="0.4" eCollide="0.25" eCollide_num="4" eCollide_a="0.25" '
        'wedge="0.2" wedge_angle="1.1" wedge_hole="0.1" wedge_count="2" wedge_swirl="0.3" '
        'epispiral="0.15" epispiral_n="6.0" epispiral_thickness="0.2" epispiral_holes="0.5"',
        1,
    )
    solid_vars_cap, solid_vars_pref = run_solid("vars-solid", solid_vars_xml)
    if any(a == b for a, b in zip(solid_vars_cap, solid_base_cap)):
        raise oracle.OracleError("ord-dof: solid eCollide/wedge/epispiral must change raster and RGB")

    # 4. Fail-closed negative controls (non-det fade, canonical quoting/entities, unsupported shape/params, de_filter_radius, variation guards).
    for tag, bad_xml, diag in (
        ("nondet-fade", base_tr.replace('size="', 'cam_dof="0.3" cam_dof_fade="0.5" size="', 1),
         b"unsupported non-deterministic cam_dof_fade"),
        ("dof-single-quote", base_tr.replace('size="', "cam_dof='0.3' size=\"", 1),
         b"ordinary active DOF settings require canonical double-quoted attributes"),
        ("dof-entity", base_tr.replace('size="', 'cam_dof="&#48;.3" size="', 1),
         b"ordinary active DOF settings require canonical double-quoted attributes"),
        ("bad-shape", base_tr.replace('size="', 'cam_dof="0.3" cam_dof_shape="STARBLUR" size="', 1),
         b"unsupported cam_dof_shape"),
        ("param1-bubble", base_tr.replace('size="', 'cam_dof="0.3" cam_dof_shape="BUBBLE" cam_dof_param1="0.5" size="', 1),
         b"unsupported flame attribute: cam_dof_param1"),
        ("param2-rect", base_tr.replace('size="', 'cam_dof="0.3" cam_dof_shape="RECT" cam_dof_param2="1" size="', 1),
         b"unsupported flame attribute: cam_dof_param2"),
        ("nblur-dof-edges", base_tr.replace('size="', 'cam_dof="0.3" cam_dof_shape="NBLUR" cam_dof_param1="16385" size="', 1),
         b"16384 edges"),
        ("de-filter-radius-nan", base_tr.replace('size="', 'de_filter_radius="NaN" size="', 1),
         b"invalid de_filter_radius"),
        ("ecollide-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" eCollide_num="3"', 1),
         b"eCollide parameters require an eCollide variation"),
        ("wedge-single-quote", base_tr.replace('linear3D="0.75"', "wedge='0.5'", 1),
         b"wedge requires canonical double-quoted attributes"),
        ("wedge-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.5" wedge="0.5" wedge_fx_priority="2"', 1),
         b"unsupported wedge priority override"),
        ("epispiral-wfield", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" epispiral="0.5"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
    ):
        src = work / f"ord-dof-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"ord-dof-bad-{tag}-rust"
        res = subprocess.run([str(capture_bin), str(src), str(rej), *args],
                             cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"ord-dof: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("ordinary active DOF and eCollide/wedge/epispiral: Rust matches 2x Java across 9 positive controls "
          "(DOF-only 3D, DOF+POINT symmetry, 5 DOF shapes incl. legacy/new_dof/non-2 exp, ordinary + solid eCollide/wedge/epispiral); "
          "12 invalid controls rejected", flush=True)
    return {
        **{f"dof_{k}_rgb_sha256": v for k, v in dof_caps.items()},
        "vars_ord_rgb_sha256": oracle.sha256_file(vars_ord_pref.with_suffix(".rgb")),
        "vars_solid_rgb_sha256": oracle.sha256_file(solid_vars_pref.with_suffix(".rgb")),
    }


def check_pr3_legacy_smartcrop_ztrio(probe_pool, work, capture_bin):
    """Verify inert de_filter_radius, legacy xform antialias_amount/radius, full post_smartcrop, and zcone/zscale/pre_ztranslate."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    doc_args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), "document", "document",
                "1", "3", "0", "MITCHELL_SMOOTH", "false"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, flame_text, *, use_doc_aa=False):
        scene = work / f"pr3-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_args = doc_args if use_doc_aa else args
        r_args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), "document", "document"] if use_doc_aa else args
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr3-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *j_args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0))
        compare(j_caps[0], j_caps[1], f"pr3 {tag} Java repeat")
        rpref = work / f"pr3-{tag}-rust"
        _run_cmd([str(capture_bin), str(scene), str(rpref), *r_args],
                 cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=3, radius=0)
        compare(j_caps[0], rcap, f"pr3 {tag} Rust")
        return j_caps[0], rpref

    def run_solid(tag, flame_text):
        scene = work / f"pr3-solid-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr3-solid-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"pr3 solid {tag}: Java did not repeat")
        rpref = work / f"pr3-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(scene), str(rpref), *args],
                 cwd=oracle.ROOT, check=True, timeout=120)
        rcap = tuple(rpref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if rcap != j_caps[0]:
            raise oracle.OracleError(f"pr3 solid {tag}: Rust solid raster or RGB differs from pinned Java")
        return j_caps[0], rpref

    # 1. Inert de_filter_radius="7" matches baseline byte-for-byte in 2x Java and Rust.
    tr_base, _ = run_ord("base", base_tr)
    de_cap, de_pref = run_ord("de-inert", base_tr.replace('size="', 'de_filter_radius="7" size="', 1))
    compare(tr_base, de_cap, "pr3 de_filter_radius inertness")

    # 2. Legacy xform antialias_amount/radius: matches baseline under --corpus override,
    #    updates document AA under document AA mode, and preserves ordinary-then-final precedence.
    xf_aa_xml = base_tr.replace(
        'linear3D="0.75"',
        'antialias_amount="0.75" antialias_radius="0.36" linear3D="0.75"',
        1,
    )
    xf_aa_corpus, _ = run_ord("xform-aa-corpus", xf_aa_xml, use_doc_aa=False)
    compare(tr_base, xf_aa_corpus, "pr3 xform antialias --corpus override")
    xf_aa_doc, xf_aa_pref = run_ord("xform-aa-doc", xf_aa_xml, use_doc_aa=True)
    if xf_aa_doc[0] == tr_base[0] or xf_aa_doc[1] == tr_base[1]:
        raise oracle.OracleError("pr3: xform antialias_amount/radius must change document-AA raster and RGB")

    xf_aa_inter_xml = base_tr.replace(
        '<xform ',
        '<finalxform antialias_amount="0.75" antialias_radius="0.36" color="0" symmetry="1" '
        'linear3D="1" coefs="1 0 0 1 0 0"/>\n  <xform ',
        1,
    ).replace(
        'linear3D="0.75"',
        'antialias_amount="0.4" antialias_radius="0.2" linear3D="0.75"',
        1,
    )
    xf_aa_inter_doc, _ = run_ord("xform-aa-inter-doc", xf_aa_inter_xml, use_doc_aa=True)
    if xf_aa_inter_doc[0] == tr_base[0] or xf_aa_inter_doc[1] == tr_base[1]:
        raise oracle.OracleError("pr3: interleaved final/ordinary xform AA must change document-AA raster and RGB")

    # 3. Full post_smartcrop (polygon roundstr/roundwidth/distortion/edge/scatter/offset + radial + cropmode=2 carry + post_scrop_* alias).
    sc_poly_xml = base_tr.replace(
        'linear3D="0.75"',
        'linear3D="0.75" post_smartcrop="0.9" post_smartcrop_fx_priority="1" post_smartcrop_power="5" '
        'post_smartcrop_radius="0.65" post_smartcrop_roundstr="0.35" post_smartcrop_roundwidth="1.4" '
        'post_smartcrop_distortion="1.25" post_smartcrop_edge="0.12" post_smartcrop_scatter="0.2" '
        'post_smartcrop_offset="0.05" post_smartcrop_cropmode="1" post_smartcrop_static="2"',
        1,
    )
    sc_poly_cap, sc_poly_pref = run_ord("scrop-poly", sc_poly_xml)
    if sc_poly_cap[0] == tr_base[0] or sc_poly_cap[1] == tr_base[1]:
        raise oracle.OracleError("pr3: post_smartcrop polygon must change raster and RGB")

    sc_rad_carry_xml = base_tr.replace(
        'linear3D="0.75"',
        'linear3D="0.75" post_smartcrop="0.85" post_scrop_power="1.25" post_scrop_radius="0.8" '
        'post_scrop_edge="0.15" post_scrop_scatter="0.3" post_scrop_offset="0.08" '
        'post_scrop_cropmode="0" post_scrop_static="0" '
        'post_smartcrop#1#="0.9" post_smartcrop#1#_power="4" post_smartcrop#1#_radius="0.7" '
        'post_smartcrop#1#_cropmode="2" post_smartcrop#1#_static="-1"',
        1,
    )
    sc_rc_cap, sc_rc_pref = run_ord("scrop-radial-carry", sc_rad_carry_xml)
    if sc_rc_cap[0] == tr_base[0] or sc_rc_cap[1] == tr_base[1]:
        raise oracle.OracleError("pr3: post_smartcrop radial + carry must change raster and RGB")

    # 4. 3D z-trio (zcone, zscale, pre_ztranslate + #1# duplicate) on ordinary (with 3D camera) and solid.
    ord_3d_base = base_tr.replace('center="0 0"', 'center="0 0" cam_pitch="35" cam_persp="0.25"', 1)
    ord_3d_cap, _ = run_ord("3d-base", ord_3d_base)
    ztrio_ord_xml = ord_3d_base.replace(
        'linear3D="0.75"',
        'pre_ztranslate="0.3" pre_ztranslate_fx_priority="-1" linear3D="0.75" '
        'zcone="0.4" zcone_fx_priority="0" zscale="0.6" zscale#1#="-0.2"',
        1,
    )
    ztrio_ord_cap, ztrio_ord_pref = run_ord("ztrio-ord", ztrio_ord_xml)
    if ztrio_ord_cap[0] == ord_3d_cap[0] or ztrio_ord_cap[1] == ord_3d_cap[1]:
        raise oracle.OracleError("pr3: ordinary zcone/zscale/pre_ztranslate must change 3D raster and RGB")

    solid_off_xml = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base_cap, _ = run_solid("base", solid_off_xml)
    solid_pr3_xml = solid_off_xml.replace(
        'linear3D="1"',
        'pre_ztranslate="0.25" linear3D="1" zcone="0.35" zscale="0.4" '
        'post_smartcrop="0.95" post_smartcrop_power="5" post_smartcrop_radius="0.9" post_smartcrop_distortion="1.15"',
        1,
    )
    solid_pr3_cap, solid_pr3_pref = run_solid("ztrio-scrop", solid_pr3_xml)
    if any(a == b for a, b in zip(solid_pr3_cap, solid_base_cap)):
        raise oracle.OracleError("pr3: solid z-trio + post_smartcrop must change raster and RGB")

    # 5. Fail-closed negative controls.
    for tag, bad_xml, diag in (
        ("de-single-quote", base_tr.replace('size="', "de_filter_radius='7' size=\"", 1),
         b"de_filter_radius requires canonical double-quoted attributes"),
        ("xf-aa-single-quote", base_tr.replace('linear3D="0.75"', "antialias_amount='0.75' linear3D=\"0.75\"", 1),
         b"xform antialias_amount requires canonical double-quoted attributes"),
        ("scrop-orphan-alias", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_scrop_power="5"', 1),
         b"post_smartcrop"),
        ("scrop-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_smartcrop="1" post_smartcrop_fx_priority="0"', 1),
         b"unsupported post_smartcrop priority override"),
        ("scrop-inf-roundcoeff", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_smartcrop="1" post_smartcrop_power="10" post_smartcrop_roundstr="1e308"', 1),
         b"post_smartcrop derived parameters must be finite"),
        ("zcone-sibling-single-quote", base_tr.replace('linear3D="0.75"', "linear3D='0.75' zcone=\"0.5\"", 1),
         b"zcone requires canonical double-quoted attributes"),
        ("zcone-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" zcone="0.5" zcone_fx_priority="2"', 1),
         b"unsupported zcone priority override"),
        ("zscale-wfield", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" zscale="0.5"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("prez-single-quote", base_tr.replace('linear3D="0.75"', "pre_ztranslate='0.5' linear3D=\"0.75\"", 1),
         b"pre_ztranslate requires canonical double-quoted attributes"),
    ):
        src = work / f"pr3-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"pr3-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"pr3: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("PR3 (inert de_filter_radius, xform antialias_amount/radius, full post_smartcrop, zcone/zscale/pre_ztranslate): "
          "Rust matches 2x Java across 8 positive controls; 9 invalid controls rejected", flush=True)
    return {
        "de_inert_rgb_sha256": oracle.sha256_file(de_pref.with_suffix(".rgb")),
        "xform_aa_doc_rgb_sha256": oracle.sha256_file(xf_aa_pref.with_suffix(".rgb")),
        "scrop_poly_rgb_sha256": oracle.sha256_file(sc_poly_pref.with_suffix(".rgb")),
        "scrop_radial_carry_rgb_sha256": oracle.sha256_file(sc_rc_pref.with_suffix(".rgb")),
        "ztrio_ord_rgb_sha256": oracle.sha256_file(ztrio_ord_pref.with_suffix(".rgb")),
        "solid_pr3_rgb_sha256": oracle.sha256_file(solid_pr3_pref.with_suffix(".rgb")),
    }


def check_pr4_compact_vars(probe_pool, work, capture_bin):
    """Verify bTransform, loonie, eyefish, rays, bSwirl, sphericalN, whorl, shredlin, eMotion, butterfly across ordinary and solid scenes."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, flame_text):
        scene = work / f"pr4-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr4-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0))
        compare(j_caps[0], j_caps[1], f"pr4 {tag} Java repeatability")
        rpref = work / f"pr4-{tag}-rust"
        _run_cmd([str(capture_bin), str(scene), str(rpref), *args],
                 cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=3, radius=0)
        compare(j_caps[0], rcap, f"pr4 {tag} Rust vs Java")
        return j_caps[0], rpref

    def run_solid(tag, flame_text):
        scene = work / f"pr4-solid-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr4-solid-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"pr4 solid {tag}: Java did not repeat")
        rpref = work / f"pr4-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(scene), str(rpref), *args],
                 cwd=oracle.ROOT, check=True, timeout=120)
        rcap = tuple(rpref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if rcap != j_caps[0]:
            raise oracle.OracleError(f"pr4 solid {tag}: Rust solid raster or RGB differs from pinned Java")
        return j_caps[0], rpref

    tr_base, _ = run_ord("base", base_tr)

    # 1. Ordinary pack A: bTransform (+ #1#), loonie, eyefish, rays, bSwirl.
    ord_a_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'bTransform="0.35" bTransform_rotate="0.25" bTransform_power="3" bTransform_move="0.1" bTransform_split="0.08" '
        'bTransform#1#="0.15" bTransform#1#_power="2" loonie="0.3" eyefish="0.25" rays="0.15" '
        'bSwirl="0.2" bSwirl_in="0.12" bSwirl_out="-0.18"',
        1,
    )
    ord_a_cap, ord_a_pref = run_ord("ord-a", ord_a_xml)
    if ord_a_cap[0] == tr_base[0] or ord_a_cap[1] == tr_base[1]:
        raise oracle.OracleError("pr4: ordinary pack A must change raster and RGB")

    # 2. Ordinary pack B: linear3D BEFORE shredlin (distinguishing assignment from addition),
    #    sphericalN (primary + indexed legacy alias), whorl, eMotion, butterfly.
    ord_b_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'linear3D="0.75" shredlin="0.4" shredlin_xdistance="0.8" shredlin_xwidth="0.45" shredlin_ydistance="1.1" shredlin_ywidth="-0.3" '
        'sphericalN="0.25" sphericalN_power="3.5" sphericalN_dist="1.2" '
        'sphericalN#1#="0.15" SphericalN_Power="4" SphericalN_Dist="1.1" '
        'whorl="0.25" whorl_inside="0.2" whorl_outside="-0.3" '
        'eMotion="0.2" eMotion_move="0.3" eMotion_rotate="0.4" butterfly="0.25"',
        1,
    )
    ord_b_cap, ord_b_pref = run_ord("ord-b", ord_b_xml)
    if ord_b_cap[0] == tr_base[0] or ord_b_cap[1] == tr_base[1]:
        raise oracle.OracleError("pr4: ordinary pack B must change raster and RGB")

    # 3. Transient non-finite point before post_smartcrop recovers every 1,000 iterations and matches 2x Java.
    scrop_rec_xml = base_tr.replace(
        'weight="1.2" color="0.9" coefs="0.52 -0.16 0.16 0.52 0.45 -0.25" linear3D="1"',
        'weight="0.01" color="0.9" coefs="0 0 0 0 0 0" bSwirl="0.5" bSwirl_in="1" post_smartcrop="1" post_smartcrop_power="4" post_smartcrop_radius="1"',
        1,
    )
    scrop_rec_cap, scrop_rec_pref = run_ord("scrop-recover", scrop_rec_xml)
    if scrop_rec_cap[0] == tr_base[0] or scrop_rec_cap[1] == tr_base[1]:
        raise oracle.OracleError("pr4: post_smartcrop transient-nonfinite recovery must change raster and RGB")

    # 4. Solid (OFF shadow + preserve_z=1) exercising all 10 PR 4 variations with unchanged linear3D="1".
    solid_off_xml = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base_cap, _ = run_solid("base", solid_off_xml)
    solid_pr4_xml = solid_off_xml.replace(
        'linear3D="1"',
        'shredlin="0.15" shredlin_xdistance="0.9" shredlin_xwidth="0.5" '
        'linear3D="1" bTransform="0.2" bTransform_power="2" loonie="0.15" eyefish="0.15" '
        'rays="0.08" bSwirl="0.12" bSwirl_in="0.05" bSwirl_out="0.1" '
        'sphericalN="0.1" SphericalN_Power="3" whorl="0.12" eMotion="0.15" eMotion_move="0.2" butterfly="0.15"',
        1,
    )
    solid_pr4_cap, solid_pr4_pref = run_solid("all10", solid_pr4_xml)
    if any(a == b for a, b in zip(solid_pr4_cap, solid_base_cap)):
        raise oracle.OracleError("pr4: solid 10-variation pack must change raster and RGB")

    # 5. Fail-closed negative controls.
    for tag, bad_xml, diag in (
        ("btransform-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" bTransform_power="3"', 1),
         b"bTransform parameters require a bTransform variation"),
        ("sphericaln-orphan-alias", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" SphericalN_Power="4"', 1),
         b"sphericalN parameters require a sphericalN variation"),
        ("sphericaln-indexed-alias", base_tr.replace('linear3D="0.75"', 'sphericalN#1#="1" SphericalN_Power#1#="4"', 1),
         b"sphericalN parameters require a sphericalN variation"),
        ("sphericaln-name-delimiter", base_tr.replace('linear3D="0.75"', 'name="hello/>world" sphericalN="0.5"', 1),
         b"sphericalN requires canonical double-quoted attributes"),
        ("sphericaln-sibling-close-tag", base_tr.replace('linear3D="0.75"', 'sphericalN="0.5"', 1).replace(
            'linear3D="1" post="1 0 0 1 0.00000001 0" />', 'linear3D="1" post="1 0 0 1 0.00000001 0"></xform>', 1),
         b"sphericalN requires canonical double-quoted attributes"),
        ("whorl-bad-prio", base_tr.replace('linear3D="0.75"', 'whorl="0.5" whorl_fx_priority="2"', 1),
         b"unsupported whorl priority override"),
        ("shredlin-wfield", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" shredlin="0.5"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("emotion-sibling-single-quote", base_tr.replace('linear3D="0.75"', "linear3D='0.75' eMotion=\"0.5\"", 1),
         b"eMotion requires canonical double-quoted attributes"),
        ("rays-bad-prio", base_tr.replace('linear3D="0.75"', 'rays="0.5" rays_fx_priority="-2"', 1),
         b"unsupported rays priority override"),
    ):
        src = work / f"pr4-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"pr4-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"pr4: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("PR4 (bTransform, loonie, eyefish, rays, bSwirl, sphericalN, whorl, shredlin, eMotion, butterfly): "
          "Rust matches 2x Java across 4 positive controls; 9 invalid controls rejected", flush=True)
    return {
        "ord_a_rgb_sha256": oracle.sha256_file(ord_a_pref.with_suffix(".rgb")),
        "ord_b_rgb_sha256": oracle.sha256_file(ord_b_pref.with_suffix(".rgb")),
        "scrop_rec_rgb_sha256": oracle.sha256_file(scrop_rec_pref.with_suffix(".rgb")),
        "solid_pr4_rgb_sha256": oracle.sha256_file(solid_pr4_pref.with_suffix(".rgb")),
    }


def check_pr5_post_pre_julia_complex(probe_pool, work, capture_bin):
    """Verify julia3Dz, post_rblur, post_curl, pre_circlecrop, julian2, post_log_tile2, cpow, log, polar2, flux."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, flame_text):
        scene = work / f"pr5-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr5-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0))
        compare(j_caps[0], j_caps[1], f"pr5 {tag} Java repeatability")
        rpref = work / f"pr5-{tag}-rust"
        _run_cmd([str(capture_bin), str(scene), str(rpref), *args],
                 cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=3, radius=0)
        compare(j_caps[0], rcap, f"pr5 {tag} Rust vs Java")
        return j_caps[0], rpref

    def run_solid(tag, flame_text):
        scene = work / f"pr5-solid-{tag}.flame"
        scene.write_text(flame_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr5-solid-{tag}-{rep}"
            probe_pool.run([str(scene), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"pr5 solid {tag}: Java did not repeat")
        rpref = work / f"pr5-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(scene), str(rpref), *args],
                 cwd=oracle.ROOT, check=True, timeout=120)
        rcap = tuple(rpref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if rcap != j_caps[0]:
            raise oracle.OracleError(f"pr5 solid {tag}: Rust solid raster or RGB differs from pinned Java")
        return j_caps[0], rpref

    tr_base, _ = run_ord("base", base_tr)

    # 1. Ordinary pack A: pre_circlecrop (rim & hide via #1#), julia3Dz, julian2, post_rblur, post_curl.
    ord_a_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'pre_circlecrop="0.95" pre_circlecrop_fx_priority="-1" pre_circlecrop_radius="1.2" pre_circlecrop_x="0.05" '
        'pre_circlecrop_y="-0.05" pre_circlecrop_scatter_area="0.25" pre_circlecrop_zero="0" '
        'pre_circlecrop#1#="1" pre_circlecrop#1#_radius="0.65" pre_circlecrop#1#_zero="1" '
        'julia3Dz="0.35" julia3Dz_power="3" '
        'julian2="0.4" julian2_power="3" julian2_dist="1.1" julian2_a="0.95" julian2_b="-0.1" julian2_c="0.1" julian2_d="1.05" julian2_e="0.05" julian2_f="-0.05" '
        'post_rblur="0.95" post_rblur_fx_priority="1" post_rblur_strength="0.2" post_rblur_offset="0.4" post_rblur_center_x="0.1" post_rblur_center_y="-0.1" '
        'post_curl="0.9" post_curl_c1="0.15" post_curl_c2="-0.08"',
        1,
    )
    ord_a_cap, ord_a_pref = run_ord("ord-a", ord_a_xml)
    if ord_a_cap[0] == tr_base[0] or ord_a_cap[1] == tr_base[1]:
        raise oracle.OracleError("pr5: ordinary pack A must change raster and RGB")

    # 2. Ordinary pack B: cpow, log, polar2, flux, post_log_tile2 (plus #1# duplicate).
    ord_b_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'cpow="0.3" cpow_r="1.1" cpow_i="0.15" cpow_power="2" '
        'log="0.2" polar2="0.25" flux="0.25" flux_spread="0.35" flux#1#="0.1" flux#1#_spread="0.2" '
        'post_log_tile2="0.9" post_log_tile2_spreadx="0.25" post_log_tile2_spready="0.25" post_log_tile2_spreadz="0.1"',
        1,
    )
    ord_b_cap, ord_b_pref = run_ord("ord-b", ord_b_xml)
    if ord_b_cap[0] == tr_base[0] or ord_b_cap[1] == tr_base[1]:
        raise oracle.OracleError("pr5: ordinary pack B must change raster and RGB")

    # 3. Solid (OFF shadow + preserve_z=1) exercising all 10 PR 5 variations with unchanged linear3D="1".
    solid_off_xml = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base_cap, _ = run_solid("base", solid_off_xml)
    solid_pr5_xml = solid_off_xml.replace(
        'linear3D="1"',
        'pre_circlecrop="0.95" pre_circlecrop_radius="1.6" pre_circlecrop_zero="0" '
        'linear3D="1" julia3Dz="0.15" julia3Dz_power="3" julian2="0.15" julian2_power="2" '
        'cpow="0.1" cpow_power="2" log="0.08" polar2="0.1" flux="0.12" '
        'post_rblur="0.98" post_rblur_strength="0.08" post_rblur_offset="0.5" '
        'post_curl="0.95" post_curl_c1="0.08" post_curl_c2="-0.04" '
        'post_log_tile2="0.98" post_log_tile2_spreadx="0.1" post_log_tile2_spready="0.1" post_log_tile2_spreadz="0.05"',
        1,
    )
    solid_pr5_cap, solid_pr5_pref = run_solid("all10", solid_pr5_xml)
    if any(a == b for a, b in zip(solid_pr5_cap, solid_base_cap)):
        raise oracle.OracleError("pr5: solid 10-variation pack must change raster and RGB")

    # 4. Fail-closed negative controls (missing random-default power, indexed isolation, comment-hidden scanner marker, bad stage priorities, orphan params, wfield, canonical tag).
    for tag, bad_xml, diag in (
        ("comment-hidden-xform", base_tr.replace('<xform ', '<!-- <xform weight="7" linear3D="1" /> -->\n  <xform ', 1).replace('linear3D="0.75"', 'log="0.5"', 1),
         b"log requires canonical double-quoted attributes"),
        ("julia3dz-missing-power", base_tr.replace('linear3D="0.75"', 'julia3Dz="0.5"', 1),
         b"missing julia3Dz_power"),
        ("julia3dz-zero-power", base_tr.replace('linear3D="0.75"', 'julia3Dz="0.5" julia3Dz_power="0"', 1),
         b"julia3Dz_power must round to a nonzero integer"),
        ("julian2-missing-power", base_tr.replace('linear3D="0.75"', 'julian2="0.5"', 1),
         b"missing julian2_power"),
        ("julian2-indexed-missing-power", base_tr.replace('linear3D="0.75"', 'julian2="0.5" julian2_power="3" julian2#1#="0.5"', 1),
         b"missing julian2_power"),
        ("pre-circlecrop-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" pre_circlecrop="1" pre_circlecrop_fx_priority="0"', 1),
         b"unsupported pre_circlecrop priority override"),
        ("post-rblur-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_rblur="1" post_rblur_fx_priority="0"', 1),
         b"unsupported post_rblur priority override"),
        ("post-curl-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_curl_c1="0.2"', 1),
         b"post_curl parameters require a post_curl variation"),
        ("post-curl-indexed-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_curl#1#_c1="0.2"', 1),
         b"indexed attribute post_curl#1#_c1 requires matching post_curl#1# variation"),
        ("post-log-tile2-wfield", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" linear3D="0.75" post_log_tile2="1"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("post-log-tile2-indexed-wfield", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" linear3D="0.75" post_log_tile2#1#="1"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("cpow-single-quote", base_tr.replace('linear3D="0.75"', "cpow='0.5' linear3D=\"0.75\"", 1),
         b"cpow requires canonical double-quoted attributes"),
        ("flux-bad-prio", base_tr.replace('linear3D="0.75"', 'flux="0.5" flux_fx_priority="2"', 1),
         b"unsupported flux priority override"),
        ("flux-indexed-bad-prio", base_tr.replace('linear3D="0.75"', 'flux#1#="0.5" flux#1#_fx_priority="2"', 1),
         b"unsupported flux#1# priority override"),
    ):
        src = work / f"pr5-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"pr5-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"pr5: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("PR5 (julia3Dz, post_rblur, post_curl, pre_circlecrop, julian2, post_log_tile2, cpow, log, polar2, flux): "
          "Rust matches 2x Java across 3 positive controls; 14 invalid controls rejected", flush=True)
    return {
        "ord_a_rgb_sha256": oracle.sha256_file(ord_a_pref.with_suffix(".rgb")),
        "ord_b_rgb_sha256": oracle.sha256_file(ord_b_pref.with_suffix(".rgb")),
        "solid_pr5_rgb_sha256": oracle.sha256_file(solid_pr5_pref.with_suffix(".rgb")),
    }


def check_pr2_quick_wins(probe_pool, work, capture_bin):
    base_am = (oracle.ROOT / "fixtures/adaptive-mitchell.flame").read_text(encoding="utf-8")
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, xml_text, oversample=2, radius=1):
        src = work / f"pr2-{tag}.flame"
        src.write_text(xml_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr2-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=oversample, radius=radius))
        compare(j_caps[0], j_caps[1], f"pr2 {tag} Java repeatability")
        rpref = work / f"pr2-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rpref), *args], cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=oversample, radius=radius)
        compare(j_caps[0], rcap, f"pr2 {tag} Rust vs Java")
        return j_caps[0], rpref

    def run_solid(tag, xml_text):
        src = work / f"pr2-solid-{tag}.flame"
        src.write_text(xml_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr2-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"pr2 solid {tag}: independent Java runs differ")
        rpref = work / f"pr2-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rpref), *args], cwd=oracle.ROOT, check=True, timeout=120)
        cand = tuple(rpref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"pr2 solid {tag}: Rust solid raster or RGB differs from pinned Java")
        return j_caps[0], rpref

    # 1. Inert de_filter_amount/de_filter_curve/de_filter_adjust + mixer_mode="OFF" with leftover curves match baseline.
    am_base, _ = run_ord("am-base", base_am, oversample=2, radius=1)
    am_inert_xml = base_am.replace(
        'mixer_mode="OFF"',
        'de_filter_amount="0.5" de_filter_curve="0.4" de_filter_adjust="0.2" '
        'mixer_mode="OFF" mixer_rr_curve_enabled="false" mixer_rr_curve_point_count="2" '
        'mixer_rr_curve_x0="0" mixer_rr_curve_y0="0" mixer_rr_curve_x1="25600" mixer_rr_curve_y1="1000"',
        1,
    )
    am_inert, _ = run_ord("am-inert", am_inert_xml, oversample=2, radius=1)
    compare(am_base, am_inert, "pr2 inert de_filter_* + OFF mixer curves vs baseline")

    # 2. Active channel mixer: BRIGHTNESS (SPLINE), RGB (SPLINE/BEZIER/LINEAR), and FULL (with cross-channel).
    am_bright_xml = base_am.replace(
        'mixer_mode="OFF"',
        'mixer_mode="BRIGHTNESS" mixer_rr_curve_enabled="false" mixer_rr_curve_interpolation="SPLINE" '
        'mixer_rr_curve_point_count="5" mixer_rr_curve_x0="0" mixer_rr_curve_y0="0" '
        'mixer_rr_curve_x1="6400" mixer_rr_curve_y1="3200" mixer_rr_curve_x2="12800" mixer_rr_curve_y2="16400" '
        'mixer_rr_curve_x3="19200" mixer_rr_curve_y3="22000" mixer_rr_curve_x4="25600" mixer_rr_curve_y4="25600"',
        1,
    )
    am_bright, am_bright_pref = run_ord("am-bright", am_bright_xml, oversample=2, radius=1)
    if am_bright[0] != am_base[0] or am_bright[1] == am_base[1]:
        raise oracle.OracleError("pr2: BRIGHTNESS mixer must preserve raster and change RGB")

    am_full_xml = base_am.replace(
        'mixer_mode="OFF"',
        'mixer_mode="FULL" mixer_rr_curve_enabled="false" mixer_rr_curve_interpolation="LINEAR" '
        'mixer_rr_curve_point_count="3" mixer_rr_curve_x0="0" mixer_rr_curve_y0="0" '
        'mixer_rr_curve_x1="12800" mixer_rr_curve_y1="9600" mixer_rr_curve_x2="25600" mixer_rr_curve_y2="25600" '
        'mixer_rg_curve_interpolation="LINEAR" mixer_rg_curve_point_count="2" '
        'mixer_rg_curve_x0="0" mixer_rg_curve_y0="0" mixer_rg_curve_x1="25600" mixer_rg_curve_y1="4000" '
        'mixer_gg_curve_interpolation="BEZIER" mixer_gg_curve_point_count="4" '
        'mixer_gg_curve_x0="0" mixer_gg_curve_y0="0" mixer_gg_curve_x1="8000" mixer_gg_curve_y1="10000" '
        'mixer_gg_curve_x2="16000" mixer_gg_curve_y2="14000" mixer_gg_curve_x3="25600" mixer_gg_curve_y3="25600"',
        1,
    )
    am_full, am_full_pref = run_ord("am-full", am_full_xml, oversample=2, radius=1)
    if am_full[0] != am_base[0] or am_full[1] == am_base[1]:
        raise oracle.OracleError("pr2: FULL mixer must preserve raster and change RGB")

    # 3. Generalized auger across ordinary xform + finalxform with priorities -1/0/1 and #1# multi-instance,
    #    plus unfiltered (radius=0) RGB channel mixer (quality=20 -> non-simple LogDensityFilter branch).
    tr_base, _ = run_ord("tr-base", base_tr, oversample=3, radius=0)
    tr_rgb_xml = base_tr.replace(
        '<flame ',
        '<flame mixer_mode="RGB" mixer_rr_curve_interpolation="LINEAR" mixer_rr_curve_point_count="2" '
        'mixer_rr_curve_x0="0" mixer_rr_curve_y0="0" mixer_rr_curve_x1="25600" mixer_rr_curve_y1="19200" '
        'mixer_gg_curve_interpolation="SPLINE" mixer_gg_curve_point_count="3" '
        'mixer_gg_curve_x0="0" mixer_gg_curve_y0="0" mixer_gg_curve_x1="12800" mixer_gg_curve_y1="16000" '
        'mixer_gg_curve_x2="25600" mixer_gg_curve_y2="25600" ',
        1,
    )
    tr_rgb, tr_rgb_pref = run_ord("tr-rgb", tr_rgb_xml, oversample=3, radius=0)
    if tr_rgb[0] != tr_base[0] or tr_rgb[1] == tr_base[1]:
        raise oracle.OracleError("pr2: unfiltered RGB mixer must preserve raster and change RGB")

    ord_auger_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'auger="0.55" auger_freq="2.4" auger_weight="0.6" auger_sym="-0.25" auger_scale="1.2" '
        'auger#1#="0.2" auger#1#_fx_priority="1" auger#1#_freq="1.5" auger#1#_sym="0.3" '
        'bubble="0.25"',
        1,
    ).replace(
        '</flame>',
        '  <finalxform color="0" symmetry="1" auger="0.18" auger_fx_priority="-1" linear3D="1" coefs="1 0 0 1 0 0"/>\n</flame>',
        1,
    )
    ord_auger, ord_auger_pref = run_ord("ord-auger", ord_auger_xml, oversample=3, radius=0)
    if ord_auger[0] == tr_base[0] or ord_auger[1] == tr_base[1]:
        raise oracle.OracleError("pr2: ordinary auger must change raster and RGB")

    # 4. Multi-layer 2-layer <jwf-flame> solid with FAST shadows (verifies canonical_solid_xml + multi-layer sample_solid + per-layer shadow batches).
    hdr_end = base_solid.index('>')
    body_end = base_solid.rindex('</flame>')
    header = (
        base_solid[:hdr_end]
        .replace('<flame ', '<jwf-flame ', 1)
        .replace(' smooth_gradient="1"', '')
        .replace('name="', 'name="A&amp;B ', 1)
    )
    layer1 = base_solid[hdr_end + 1:body_end]
    layer2 = layer1.replace('linear3D="1"', 'linear3D="0.85" auger="0.25"', 1)
    jwf_solid_xml = (
        f'{header}>\n'
        f'  <layer weight="0.65" visible="1" density="1" smooth_gradient="1">{layer1}  </layer>\n'
        f'  <layer weight="0.55" visible="1" density="0.9" smooth_gradient="1">{layer2}  </layer>\n'
        f'</jwf-flame>\n'
    )
    _, jwf_solid_pref = run_solid("jwf-2layer", jwf_solid_xml)

    # 5. Fail-closed negative controls (including non-canonical layered solid delimiters).
    for tag, bad_xml, diag in (
        ("de-filter-amount-noncanon", base_am.replace('<flame ', "<flame de_filter_amount='0.5' ", 1),
         b"de_filter_amount requires canonical double-quoted attributes"),
        ("de-filter-curve-nan", base_am.replace('<flame ', '<flame de_filter_curve="NaN" ', 1),
         b"invalid de_filter_curve"),
        ("mixer-unknown", base_am.replace('mixer_mode="OFF"', 'mixer_mode="BOGUS"', 1),
         b"unsupported mixer_mode"),
        ("mixer-parent-curve", base_am.replace('mixer_mode="OFF"', 'mixer_mode="BRIGHTNESS" mixer_rr_curve_parent_curve="x"', 1),
         b"unsupported channel mixer parent_curve"),
        ("mixer-noncanon", base_am.replace('mixer_mode="OFF"', "mixer_mode='BRIGHTNESS'", 1),
         b"channel mixer requires canonical double-quoted attributes"),
        ("mixer-huge-span", base_am.replace('mixer_mode="OFF"', 'mixer_mode="BRIGHTNESS" mixer_rr_curve_point_count="2" mixer_rr_curve_x0="0" mixer_rr_curve_y0="0" mixer_rr_curve_x1="1000000" mixer_rr_curve_y1="25600"', 1),
         b"channel mixer curve subdivision exceeds limit"),
        ("auger-bad-prio", base_tr.replace('linear3D="0.75"', 'auger="0.5" auger_fx_priority="2"', 1),
         b"unsupported auger priority override"),
        ("auger-weighted", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" auger="0.5"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("jwf-solid-tab", jwf_solid_xml.replace('<jwf-flame ', '<jwf-flame\t', 1),
         b"layered solid flames require canonical double-quoted attributes"),
        ("jwf-solid-single-quote-layer", jwf_solid_xml.replace('weight="0.65"', "weight='0.65'", 1),
         b"layered solid flames require canonical double-quoted attributes"),
    ):
        src = work / f"pr2-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"pr2-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"pr2: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("PR2 (de_filter_*, ChannelMixerMode BRIGHTNESS/RGB/FULL+OFF, auger -1/0/1/#N#, 2-layer FAST solid jwf-flame): "
          "Rust matches 2x Java across 6 positive controls; 10 invalid controls rejected", flush=True)
    return {
        "am_bright_rgb_sha256": oracle.sha256_file(am_bright_pref.with_suffix(".rgb")),
        "am_full_rgb_sha256": oracle.sha256_file(am_full_pref.with_suffix(".rgb")),
        "tr_rgb_rgb_sha256": oracle.sha256_file(tr_rgb_pref.with_suffix(".rgb")),
        "ord_auger_rgb_sha256": oracle.sha256_file(ord_auger_pref.with_suffix(".rgb")),
        "jwf_solid_rgb_sha256": oracle.sha256_file(jwf_solid_pref.with_suffix(".rgb")),
    }


def check_pr3_cluster_a(probe_pool, work, capture_bin):
    """Verify post_trig, lazyTravis, polar, post_ztranslate_wf, acosech, arch across ordinary and solid."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, xml_text):
        src = work / f"pr3a-{tag}.flame"
        src.write_text(xml_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr3a-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0))
        compare(j_caps[0], j_caps[1], f"pr3a {tag} Java repeatability")
        rpref = work / f"pr3a-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rpref), *args], cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=3, radius=0)
        compare(j_caps[0], rcap, f"pr3a {tag} Rust vs Java")
        return j_caps[0], rpref

    def run_solid(tag, xml_text):
        src = work / f"pr3a-solid-{tag}.flame"
        src.write_text(xml_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr3a-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"pr3a solid {tag}: independent Java runs differ")
        rpref = work / f"pr3a-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rpref), *args], cwd=oracle.ROOT, check=True, timeout=120)
        rcap = tuple(rpref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if rcap != j_caps[0]:
            raise oracle.OracleError(f"pr3a solid {tag}: Rust solid raster or RGB differs from pinned Java")
        return j_caps[0], rpref

    tr_base, _ = run_ord("base", base_tr)

    # 1. Ordinary pack A: post_trig (combined pre + trig/hyperbolic) + lazyTravis + polar + post_ztranslate_wf.
    ord_a_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'lazyTravis="0.45" lazyTravis_spin_in="1.1" lazyTravis_spin_out="-0.6" lazyTravis_space="0.7" '
        'polar="0.35" polar#1#="0.1" '
        'post_trig="0.8" post_trig_fx_priority="1" post_trig_reciprocalpow="0.6" post_trig_log_dividepow="0.2" '
        'post_trig_asinhpow="0.15" post_trig_acoshpow="0.2" post_trig_atanhpow="0.1" post_trig_sinpow="0.25" '
        'post_trig_cospow="0.2" post_trig_tanpow="0.08" post_trig_sinhpow="0.1" post_trig_coshpow="0.1" post_trig_tanhpow="0.15" '
        'post_ztranslate_wf="0.12"',
        1,
    )
    ord_a, ord_a_pref = run_ord("ord-a", ord_a_xml)
    if ord_a[0] == tr_base[0] or ord_a[1] == tr_base[1]:
        raise oracle.OracleError("pr3a: ordinary pack A must change raster and RGB")

    # 2. Ordinary pack B: post_trig pre-only chain + acosech + arch + finalxform post_trig/polar.
    ord_b_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'acosech="0.45" arch="0.35" '
        'post_trig="0.85" post_trig_reciprocalpow="0.9" post_trig_sqrtpow="0.5" post_trig_exppow="0.3" post_trig_logpow="0.4" '
        'post_trig#1#="0.6" post_trig#1#_fx_priority="1" post_trig#1#_asinpow="0.2" post_trig#1#_acospow="0.15" post_trig#1#_atanpow="0.25"',
        1,
    ).replace(
        '</flame>',
        '  <finalxform color="0" symmetry="1" polar="0.4" post_trig="0.8" post_trig_exppow="0.5" post_ztranslate_wf="0.05" coefs="1 0 0 1 0 0"/>\n</flame>',
        1,
    )
    ord_b, ord_b_pref = run_ord("ord-b", ord_b_xml)
    if ord_b[0] == tr_base[0] or ord_b[1] == tr_base[1]:
        raise oracle.OracleError("pr3a: ordinary pack B must change raster and RGB")

    # 3. Solid (OFF shadow + preserve_z=1) exercising all 6 cluster A variations.
    solid_off = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base, _ = run_solid("base", solid_off)
    solid_pr3a_xml = solid_off.replace(
        'linear3D="1"',
        'linear3D="0.8" lazyTravis="0.25" polar="0.15" acosech="0.15" arch="0.1" '
        'post_trig="0.85" post_trig_reciprocalpow="0.5" post_trig_sinpow="0.4" post_trig_cospow="0.4" '
        'post_ztranslate_wf="-0.15"',
        1,
    )
    solid_pr3a, solid_pr3a_pref = run_solid("all6", solid_pr3a_xml)
    if any(a == b for a, b in zip(solid_pr3a, solid_base)):
        raise oracle.OracleError("pr3a: solid 6-variation pack must change raster and RGB")

    # 4. Fail-closed negative controls.
    for tag, bad_xml, diag in (
        ("post-trig-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_trig="0.5" post_trig_fx_priority="0"', 1),
         b"unsupported post_trig priority override"),
        ("post-trig-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_trig_sinpow="0.5"', 1),
         b"post_trig parameters require a post_trig variation"),
        ("post-trig-indexed-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_trig="0.5" post_trig#1#_sinpow="0.5"', 1),
         b"indexed attribute post_trig#1#_sinpow requires matching post_trig#1# variation"),
        ("lazytravis-bad-prio", base_tr.replace('linear3D="0.75"', 'lazyTravis="0.5" lazyTravis_fx_priority="2"', 1),
         b"unsupported lazyTravis priority override"),
        ("lazytravis-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" lazyTravis_space="0.5"', 1),
         b"lazyTravis parameters require a lazyTravis variation"),
        ("polar-bad-prio", base_tr.replace('linear3D="0.75"', 'polar="0.5" polar_fx_priority="2"', 1),
         b"unsupported polar priority override"),
        ("polar-indexed-bad-prio", base_tr.replace('linear3D="0.75"', 'polar#1#="0.5" polar#1#_fx_priority="2"', 1),
         b"unsupported polar#1# priority override"),
        ("post-zt-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_ztranslate_wf="0.5" post_ztranslate_wf_fx_priority="0"', 1),
         b"unsupported post_ztranslate_wf priority override"),
        ("acosech-weighted", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" acosech="0.5"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("arch-single-quote", base_tr.replace('linear3D="0.75"', "arch='0.5' linear3D=\"0.75\"", 1),
         b"arch requires canonical double-quoted attributes"),
    ):
        src = work / f"pr3a-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"pr3a-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"pr3a: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("PR3 cluster A (post_trig, lazyTravis, polar, post_ztranslate_wf, acosech, arch): "
          "Rust matches 2x Java across 3 positive controls; 10 invalid controls rejected", flush=True)
    return {
        "ord_a_rgb_sha256": oracle.sha256_file(ord_a_pref.with_suffix(".rgb")),
        "ord_b_rgb_sha256": oracle.sha256_file(ord_b_pref.with_suffix(".rgb")),
        "solid_pr3a_rgb_sha256": oracle.sha256_file(solid_pr3a_pref.with_suffix(".rgb")),
    }


def check_pr4_cluster_b(probe_pool, work, capture_bin):
    """Verify PR 4 cluster B (pre_recip, pre_bwraps2, cross2, generalized inversion, circlize, truchet, kaleidoscope, cos, post_rotate_x/y, squish, unpolar, julia, sineblur)."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, xml_text):
        src = work / f"pr4b-{tag}.flame"
        src.write_text(xml_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr4b-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0))
        compare(j_caps[0], j_caps[1], f"pr4b {tag} Java repeatability")
        rpref = work / f"pr4b-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rpref), *args], cwd=oracle.ROOT, check=True, timeout=120)
        rcap = read_capture(rpref, QUALITY, oversample=3, radius=0)
        compare(j_caps[0], rcap, f"pr4b {tag} Rust vs Java")
        return j_caps[0], rpref

    def run_solid(tag, xml_text):
        src = work / f"pr4b-solid-{tag}.flame"
        src.write_text(xml_text, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"pr4b-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"pr4b solid {tag}: independent Java runs differ")
        rpref = work / f"pr4b-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rpref), *args], cwd=oracle.ROOT, check=True, timeout=120)
        rcap = tuple(rpref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if rcap != j_caps[0]:
            raise oracle.OracleError(f"pr4b solid {tag}: Rust solid raster or RGB differs from pinned Java")
        return j_caps[0], rpref

    tr_base, _ = run_ord("base", base_tr)

    # 1. Ordinary pack A: pre_recip + pre_bwraps2 + cross2 + generalized inversion (ellipse + pnorm + color_measure) + post_rotate_x/y.
    ord_a_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'pre_recip="0.8" pre_recip_fx_priority="-1" pre_recip_reciprocalpow="0.6" pre_recip_asinhpow="0.2" '
        'pre_recip_asechpow="0.15" pre_recip_acothpow="0.1" pre_recip_zx_mult="1.1" pre_recip_zy_add="0.05" '
        'pre_bwraps2="0.7" pre_bwraps2_cellsize="1.2" pre_bwraps2_gain="1.6" pre_bwraps2_inner_twist="0.3" '
        'cross2="0.25" '
        'inversion="0.6" inversion_shape="1" inversion_a="1.2" inversion_b="0.85" inversion_rotation="0.2" '
        'inversion_pnorm_pmod="0.8" inversion_pnorm_smod="0.7" inversion_color_measure="4" inversion_color_gradient="2" '
        'post_rotate_x="0.35" post_rotate_y="-0.2"',
        1,
    )
    ord_a, ord_a_pref = run_ord("ord-a", ord_a_xml)
    if ord_a[0] == tr_base[0] or ord_a[1] == tr_base[1]:
        raise oracle.OracleError("pr4b: ordinary pack A must change raster and RGB")

    # 2. Ordinary pack B: circlize + truchet (fast + extended #1#) + kaleidoscope + cos + squish + unpolar + julia + sineblur + inversion polygon/imode + finalxform.
    ord_b_xml = base_tr.replace(
        'linear3D="0.75" bubble="0.25"',
        'circlize="0.3" circlize_hole="0.25" '
        'truchet="0.35" truchet_extended="0" truchet_arc_width="0.7" truchet_direct_color="1" '
        'truchet#1#="0.25" truchet#1#_extended="1" truchet#1#_seed="11" '
        'kaleidoscope="0.2" kaleidoscope_pull="0.1" '
        'cos="0.2" squish="0.25" squish_power="4" unpolar="0.2" julia="0.3" sineblur="0.2" sineblur_power="1.8" '
        'inversion="0.3" inversion_shape="3" inversion_a="5" inversion_imode="1" inversion_ring_mode="1" inversion_ring_scale="0.5"',
        1,
    ).replace(
        '</flame>',
        '  <finalxform color="0" symmetry="1" julia="0.6" post_rotate_x="0.2" coefs="1 0 0 1 0 0"/>\n</flame>',
        1,
    )
    ord_b, ord_b_pref = run_ord("ord-b", ord_b_xml)
    if ord_b[0] == tr_base[0] or ord_b[1] == tr_base[1]:
        raise oracle.OracleError("pr4b: ordinary pack B must change raster and RGB")

    # 3. Solid (OFF shadow + preserve_z=1) exercising pre_recip, pre_bwraps2, cross2, inversion shape=0, circlize, cos, post_rotate_x/y, squish, julia, sineblur.
    solid_off = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base, _ = run_solid("base", solid_off)
    solid_pr4b_xml = solid_off.replace(
        'linear3D="1"',
        'pre_recip="0.85" pre_recip_reciprocalpow="0.7" pre_recip_exppow="0.25" '
        'pre_bwraps2="0.75" pre_bwraps2_cellsize="1.1" '
        'cross2="0.2" inversion="0.35" inversion_shape="0" inversion_scale="1.1" '
        'circlize="0.2" cos="0.15" squish="0.2" julia="0.25" sineblur="0.15" '
        'post_rotate_x="0.3" post_rotate_y="-0.25"',
        1,
    )
    solid_pr4b, solid_pr4b_pref = run_solid("solid", solid_pr4b_xml)
    if any(a == b for a, b in zip(solid_pr4b, solid_base)):
        raise oracle.OracleError("pr4b: solid cluster B pack must change raster and RGB")

    # 4. Fail-closed negative controls.
    for tag, bad_xml, diag in (
        ("prerecip-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" pre_recip="0.5" pre_recip_fx_priority="0"', 1),
         b"unsupported pre_recip priority override"),
        ("prerecip-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" pre_recip_asechpow="0.5"', 1),
         b"pre_recip parameters require a pre_recip variation"),
        ("prebwraps2-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" pre_bwraps2="0.5" pre_bwraps2_fx_priority="0"', 1),
         b"unsupported pre_bwraps2 priority override"),
        ("cross2-bad-prio", base_tr.replace('linear3D="0.75"', 'cross2="0.5" cross2_fx_priority="2"', 1),
         b"unsupported cross2 priority override"),
        ("inv-bad-shape", base_tr.replace('linear3D="0.75"', 'inversion="0.5" inversion_shape="7"', 1),
         b"unsupported inversion shape"),
        ("inv-bad-imode", base_tr.replace('linear3D="0.75"', 'inversion="0.5" inversion_imode="3"', 1),
         b"unsupported inversion_imode"),
        ("inv-single-quote", base_tr.replace('linear3D="0.75"', "inversion='0.5' inversion_shape=\"0\"", 1),
         b"inversion requires canonical double-quoted attributes"),
        ("truchet-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" truchet_seed="12"', 1),
         b"truchet parameters require a truchet variation"),
        ("postrotx-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_rotate_x="0.5" post_rotate_x_fx_priority="0"', 1),
         b"unsupported post_rotate_x priority override"),
        ("julia-weighted", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" julia="0.5"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
    ):
        src = work / f"pr4b-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"pr4b-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"pr4b: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("PR4 cluster B (pre_recip, pre_bwraps2, cross2, inversion shapes 0/1/3, circlize, truchet, kaleidoscope, cos, post_rotate_x/y, squish, unpolar, julia, sineblur): "
          "Rust matches 2x Java across 3 positive controls; 10 invalid controls rejected", flush=True)
    return {
        "ord_a_rgb_sha256": oracle.sha256_file(ord_a_pref.with_suffix(".rgb")),
        "ord_b_rgb_sha256": oracle.sha256_file(ord_b_pref.with_suffix(".rgb")),
        "solid_pr4b_rgb_sha256": oracle.sha256_file(solid_pr4b_pref.with_suffix(".rgb")),
    }


def check_o4_pr1_falloff_family(probe_pool, work, capture_bin):
    """Verify Option 4 PR 1: falloff2, post_falloff2, falloff3, pre_falloff3, post_falloff3 + spaced-attr fail-closed guards."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, xml):
        src = work / f"o4p1-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"o4p1-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0))
        compare(j_caps[0], j_caps[1], f"o4p1 {tag} Java repeatability")
        rust = work / f"o4p1-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = read_capture(rust, QUALITY, oversample=3, radius=0)
        compare(j_caps[0], cand, f"o4p1 {tag} Rust vs Java")
        return j_caps[0], rust

    def run_solid(tag, xml):
        src = work / f"o4p1-solid-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"o4p1-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"o4p1-solid-{tag}: Java repeat differed")
        rust = work / f"o4p1-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"o4p1-solid-{tag}: Rust differed from Java")
        return j_caps[0], rust

    tr_base, _ = run_ord("base", base_tr)

    # 1. Ordinary flame exercising falloff2 (type 0/1/2 + #1#), post_falloff2 (type 1 + finalxform), and color modulation.
    ord_f2_xml = base_tr.replace(
        'linear3D="0.75"',
        'falloff2="0.6" falloff2_scatter="2.2" falloff2_mindist="0.15" falloff2_mul_x="0.9" falloff2_mul_y="0.7" falloff2_mul_z="0.4" falloff2_mul_c="0.5" falloff2_type="1" falloff2_invert="1" '
        'falloff2#1#="0.3" falloff2#1#_scatter="1.5" falloff2#1#_type="2" '
        'post_falloff2="0.25" post_falloff2_scatter="1.8" post_falloff2_type="0" post_falloff2_mul_c="0.3"',
        1,
    ).replace(
        '</flame>',
        '  <finalxform color="0" symmetry="1" linear3D="1" post_falloff2="0.15" post_falloff2_type="1" post_falloff2_scatter="1.4" coefs="1 0 0 1 0 0"/>\n</flame>',
        1,
    )
    ord_f2, ord_f2_pref = run_ord("ord-f2", ord_f2_xml)
    if ord_f2[0] == tr_base[0] or ord_f2[1] == tr_base[1]:
        raise oracle.OracleError("o4p1: ordinary falloff2 pack must change raster and RGB")

    # 2. Ordinary flame exercising pre_falloff3 (log+square), falloff3 (radial+circle), and post_falloff3 (gaussian+invert).
    ord_f3_xml = base_tr.replace(
        'linear3D="0.75"',
        'pre_falloff3="0.9" pre_falloff3_blur_type="2" pre_falloff3_blur_shape="1" pre_falloff3_blur_strength="2.0" pre_falloff3_min_distance="0.1" pre_falloff3_mul_c="0.4" pre_falloff3_alpha="0.3" '
        'falloff3="0.75" falloff3_blur_type="1" falloff3_blur_shape="0" falloff3_blur_strength="2.5" falloff3_min_distance="0.1" falloff3_mul_c="0.5" falloff3_alpha="0.25" '
        'post_falloff3="0.95" post_falloff3_fx_priority="1" post_falloff3_blur_type="0" post_falloff3_blur_shape="1" post_falloff3_blur_strength="1.8" post_falloff3_invert_distance="1" post_falloff3_mul_c="0.35"',
        1,
    )
    ord_f3, ord_f3_pref = run_ord("ord-f3", ord_f3_xml)
    if ord_f3[0] == tr_base[0] or ord_f3[1] == tr_base[1]:
        raise oracle.OracleError("o4p1: ordinary falloff3 pack must change raster and RGB")

    # 3. Solid (OFF shadow + preserve_z=1) exercising all 5 falloff variations together.
    solid_off = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base, _ = run_solid("base", solid_off)
    solid_fo_xml = solid_off.replace(
        'linear3D="1"',
        'pre_falloff3="0.95" pre_falloff3_blur_type="1" pre_falloff3_blur_strength="1.8" pre_falloff3_mul_c="0.5" '
        'falloff2="0.55" falloff2_type="2" falloff2_scatter="1.6" falloff2_mul_c="0.6" '
        'falloff3="0.45" falloff3_blur_type="2" falloff3_blur_shape="1" falloff3_blur_strength="1.9" falloff3_mul_c="0.3" '
        'post_falloff2="0.2" post_falloff2_type="1" post_falloff2_mul_c="0.25" '
        'post_falloff3="0.9" post_falloff3_blur_type="0" post_falloff3_blur_strength="1.5" post_falloff3_mul_c="0.4"',
        1,
    )
    solid_fo, solid_fo_pref = run_solid("solid", solid_fo_xml)
    if any(a == b for a, b in zip(solid_fo, solid_base)):
        raise oracle.OracleError("o4p1: solid falloff pack must change raster and RGB")

    # 4. Fail-closed negative controls (orphan params, bad priority, non-canonical quotes, weighting field, malformed spaced attrs).
    for tag, bad_xml, diag in (
        ("f2-bad-prio", base_tr.replace('linear3D="0.75"', 'falloff2="0.5" falloff2_fx_priority="2"', 1),
         b"unsupported falloff2 priority override"),
        ("f2-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" falloff2_scatter="2.0"', 1),
         b"falloff2 parameters require a falloff2 variation"),
        ("pf2-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_falloff2="0.5" post_falloff2_fx_priority="0"', 1),
         b"unsupported post_falloff2 priority override"),
        ("pre3-bad-prio", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" pre_falloff3="0.5" pre_falloff3_fx_priority="0"', 1),
         b"unsupported pre_falloff3 priority override"),
        ("f3-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" falloff3_blur_strength="2.0"', 1),
         b"falloff3 parameters require a falloff3 variation"),
        ("pf3-single-quote", base_tr.replace('linear3D="0.75"', "linear3D=\"0.75\" post_falloff3='0.5'", 1),
         b"post_falloff3 requires canonical double-quoted attributes"),
        ("f3-weighted", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" falloff3="0.5"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("spaced-attr-smush", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" smush rod="1.0"', 1),
         b"expected '='"),
    ):
        src = work / f"o4p1-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"o4p1-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"o4p1: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("O4 PR1 (falloff2, post_falloff2, falloff3, pre_falloff3, post_falloff3): "
          "Rust matches 2x Java across 3 positive controls; 8 invalid controls rejected", flush=True)
    return {
        "ord_f2_rgb_sha256": oracle.sha256_file(ord_f2_pref.with_suffix(".rgb")),
        "ord_f3_rgb_sha256": oracle.sha256_file(ord_f3_pref.with_suffix(".rgb")),
        "solid_fo_rgb_sha256": oracle.sha256_file(solid_fo_pref.with_suffix(".rgb")),
    }


def check_o4_pr2_procedural_3d_cluster(probe_pool, work, capture_bin):
    """Verify Option 4 PR 2: synth, grid3d_wf, plane_wf, loonie2, circleRand, scrambly, bCollide, rays1, waffle, rippled, ripple, bMod, twoface, murl2."""
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--corpus"]
    solid_args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS))) + ["--solid"]

    def run_ord(tag, xml):
        src = work / f"o4p2-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"o4p2-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(read_capture(pref, QUALITY, oversample=3, radius=0))
        compare(j_caps[0], j_caps[1], f"o4p2 {tag} Java repeatability")
        rust = work / f"o4p2-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = read_capture(rust, QUALITY, oversample=3, radius=0)
        compare(j_caps[0], cand, f"o4p2 {tag} Rust vs Java")
        return j_caps[0], rust

    def run_solid(tag, xml):
        src = work / f"o4p2-solid-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"o4p2-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"o4p2-solid-{tag}: Java repeat differed")
        rust = work / f"o4p2-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"o4p2-solid-{tag}: Rust differed from Java")
        return j_caps[0], rust

    tr_base, _ = run_ord("base", base_tr)

    # 1. Ordinary pack A: synth (mode 3 + bezier smooth + wave layers b/c + #1# mode 7), loonie2, circleRand, scrambly, bCollide, waffle.
    ord_a_xml = base_tr.replace(
        'linear3D="0.75"',
        'synth="0.45" synth_a="1.1" synth_mode="3" synth_power="-1.5" synth_mix="0.8" synth_smooth="1" '
        'synth_b="0.5" synth_b_type="2" synth_b_skew="0.2" synth_b_frq="3.0" synth_c="0.3" synth_c_type="7" synth_c_frq="4.0" synth_c_layer="1" '
        'synth#1#="0.15" synth#1#_mode="7" synth#1#_b="0.4" synth#1#_b_type="0" '
        'loonie2="0.25" loonie2_sides="5" loonie2_star="0.2" loonie2_circle="-0.1" '
        'circleRand="0.2" circleRand_Sc="0.9" circleRand_Dens="0.65" circleRand_Seed="11" '
        'scrambly="0.2" scrambly_l="4" scrambly_seed="77" scrambly_byrows="1" scrambly_cellsize="1.5" '
        'waffle="0.2" waffle_slices="6" waffle_rotation="0.4"',
        1,
    ).replace(
        '</flame>',
        '  <finalxform color="0" symmetry="1" bCollide="0.85" bCollide_num="3" bCollide_a="0.35" coefs="1 0 0 1 0 0"/>\n</flame>',
        1,
    )
    ord_a, ord_a_pref = run_ord("ord-a", ord_a_xml)
    if ord_a[0] == tr_base[0] or ord_a[1] == tr_base[1]:
        raise oracle.OracleError("o4p2: ordinary pack A must change raster and RGB")

    # 2. Ordinary pack B: rays1 (on xform 1) + rippled, bMod, twoface, murl2 (additive after rays1),
    #    ripple (on xform 2 so rays1 is never overwritten), and synth mode 1005 (in finalxform).
    ord_b_xml = base_tr.replace(
        'linear3D="0.75"',
        'rays1="0.18" rippled="0.2" bMod="0.25" bMod_radius="1.4" bMod_distance="0.5" twoface="0.25" murl2="0.25" murl2_c="0.3" murl2_power="3.8"',
        1,
    ).replace(
        'linear3D="0.7"',
        'ripple="0.65" ripple_frequency="2.2" ripple_amplitude="0.6" ripple_phase="0.25" ripple_fixed_dist_calc="1"',
        1,
    ).replace(
        '</flame>',
        '  <finalxform color="0" symmetry="1" synth="0.8" synth_mode="1005" synth_power="1.1" synth_b="0.4" synth_b_type="8" synth_b_frq="4.0" coefs="1 0 0 1 0 0"/>\n</flame>',
        1,
    )
    ord_b, ord_b_pref = run_ord("ord-b", ord_b_xml)
    if ord_b[0] == tr_base[0] or ord_b[1] == tr_base[1]:
        raise oracle.OracleError("o4p2: ordinary pack B must change raster and RGB")

    # 3. Solid (OFF shadow) exercising grid3d_wf (with nonzero spread + rotation), post grid3d_wf (zero spread), and plane_wf (axis=2, color_mode=3).
    solid_off = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base, _ = run_solid("base", solid_off)
    solid_3d_xml = solid_off.replace(
        'linear3D="1"',
        'grid3d_wf="0.6" grid3d_wf_size="0.45" grid3d_wf_size_spread="0.4" grid3d_wf_spacing="0.8" grid3d_wf_alpha="0.25" grid3d_wf_beta_spread="0.3" '
        'plane_wf="0.45" plane_wf_position="1.2" plane_wf_size="3.5" plane_wf_axis="2" plane_wf_direct_color="1" plane_wf_color_mode="3" '
        'grid3d_wf#1#="0.2" grid3d_wf#1#_fx_priority="1" grid3d_wf#1#_size="0.3"',
        1,
    )
    solid_3d, solid_3d_pref = run_solid("solid", solid_3d_xml)
    if any(a == b for a, b in zip(solid_3d, solid_base)):
        raise oracle.OracleError("o4p2: solid 3D pack must change raster and RGB")

    # 4. Fail-closed negative controls.
    for tag, bad_xml, diag in (
        ("synth-bad-prio", base_tr.replace('linear3D="0.75"', 'synth="0.5" synth_fx_priority="2"', 1),
         b"unsupported synth priority override"),
        ("synth-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" synth_b_frq="2.0"', 1),
         b"synth parameters require a synth variation"),
        ("grid3d-dup-spread", base_tr.replace('linear3D="0.75"', 'grid3d_wf="0.5" grid3d_wf_size_spread="0.5" grid3d_wf#1#="0.5" grid3d_wf#1#_beta_spread="0.3"', 1),
         b"unsupported multiple grid3d_wf variations with nonzero spread"),
        ("plane-nonempty-cmap", base_tr.replace('linear3D="0.75"', 'plane_wf="0.5" plane_wf_colormap_filename="6162"', 1),
         b"unsupported non-empty plane_wf_colormap_filename"),
        ("plane-nonempty-displ", base_tr.replace('linear3D="0.75"', 'plane_wf="0.5" plane_wf_displ_map_filename="6162"', 1),
         b"unsupported non-empty plane_wf_displ_map_filename"),
        ("plane-recv-shadows", base_tr.replace('linear3D="0.75"', 'plane_wf="0.5" plane_wf_receive_only_shadows="1"', 1),
         b"unsupported plane_wf_receive_only_shadows"),
        ("plane-cmap-mode", base_tr.replace('linear3D="0.75"', 'plane_wf="0.5" plane_wf_direct_color="1" plane_wf_color_mode="0"', 1),
         b"unsupported plane_wf colormap color_mode"),
        ("loonie2-orphan", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" loonie2_sides="5"', 1),
         b"loonie2 parameters require a loonie2 variation"),
        ("murl2-single-quote", base_tr.replace('linear3D="0.75"', "murl2='0.5'", 1),
         b"murl2 requires canonical double-quoted attributes"),
        ("scrambly-oob-seed", base_tr.replace('linear3D="0.75"', 'scrambly="0.5" scrambly_l="4" scrambly_byrows="0" scrambly_seed="-1043945858"', 1),
         b"scrambly PRNG produced out-of-bounds shuffle index"),
        ("dla-nondet", base_tr.replace('linear3D="0.75"', 'dla_wf="0.5"', 1),
         b"unsupported xform attribute: dla_wf"),
    ):
        src = work / f"o4p2-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"o4p2-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"o4p2: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("O4 PR2 (synth, grid3d_wf, plane_wf, loonie2, circleRand, scrambly, bCollide, rays1, waffle, rippled, ripple, bMod, twoface, murl2): "
          "Rust matches 2x Java across 3 positive controls; 11 invalid controls rejected", flush=True)
    return {
        "ord_a_rgb_sha256": oracle.sha256_file(ord_a_pref.with_suffix(".rgb")),
        "ord_b_rgb_sha256": oracle.sha256_file(ord_b_pref.with_suffix(".rgb")),
        "solid_3d_rgb_sha256": oracle.sha256_file(solid_3d_pref.with_suffix(".rgb")),
    }


def check_v2_pr3_parity_2150(probe_pool, work, capture_bin):
    """Verify Desktop Studio v2 PR 3: 76 deterministic variations, generalized dc_perlin (normal + prio 1), gamma==0 log10/pow parity, and inert loop_frames/grad_edit_color_curves/cam_zdimish/cam_dof_param6."""
    args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--corpus"]
    solid_args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid"]
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")

    def run_ord(tag, xml):
        src = work / f"v2p3-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"v2p3-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"v2p3-{tag}: Java repeat differed")
        rust = work / f"v2p3-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"v2p3-{tag}: Rust differed from Java")
        return j_caps[0]

    def run_solid(tag, xml):
        src = work / f"v2p3-solid-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"v2p3-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"v2p3-solid-{tag}: Java repeat differed")
        rust = work / f"v2p3-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"v2p3-solid-{tag}: Rust differed from Java")
        return j_caps[0]

    tr_base = run_ord("base", base_tr)

    # 1. Inert root attributes must be byte-identical to omitted in 2x Java and Rust.
    inert_xml = base_tr.replace(
        'scale="50"',
        'scale="50" loop_frames="100" grad_edit_color_curves="" cam_zdimish="0" cam_dof_param6="0.25"',
        1,
    )
    if run_ord("inert-attrs", inert_xml) != tr_base:
        raise oracle.OracleError("v2p3: inert attrs must match base byte-for-byte")

    # 2. Gamma=0 control on identical geometry (verifies Java fast_pow + java_log::log10 parity).
    gamma0_xml = base_tr.replace('gamma="4.0" gamma_threshold="0.04"', 'gamma="0" gamma_threshold="0.05"', 1)
    if 'gamma="0"' not in gamma0_xml:
        raise oracle.OracleError("v2p3: missing gamma=4.0 fixture anchor")
    gamma0 = run_ord("gamma-zero", gamma0_xml)
    if gamma0[0] != tr_base[0] or gamma0[1] == tr_base[1]:
        raise oracle.OracleError("v2p3: gamma=0 must preserve raster and change RGB")

    # 3. Pack A (ordinary, gamma=0 + waves4_wf damping + Wave 3A/3B core + aliases; lazysensen on its own xform).
    pack_a_xml = (
        base_tr
        .replace('gamma="4.0" gamma_threshold="0.04"', 'gamma="0" gamma_threshold="0.05"', 1)
        .replace(
            'linear3D="0.75"',
            'pre_spin_z="0.3" onion2="0.2" sph3D="0.15" devil_warp="0.15" parallel="0.15" '
            'phoenix_julia="0.2" phoenix_power="3" glynnia3="0.15" collideoscope="0.15" '
            'pointgrid3d_wf="0.15" secant2="0.1" csc="0.1" sec="0.1" sech="0.1" sin="0.15" '
            'sinusoidal="0.2" tan="0.1" fisheye="0.15" bent="0.15" flipcircle="0.15" '
            'spiralwing="0.1" noise="0.1" perspective="0.15" post_spin_z="0.2"',
            1,
        )
        .replace(
            'linear3D="1"',
            'circus="0.15" circlesplit="0.15" exblur="0.15" pie="0.15" '
            'pie3D="0.15" blob="0.15" vogel="0.1" julian3Dx="0.15" julian3Dx_power="3" '
            'log_db="0.1" cpow3="0.15" cpow_r="1.1" scry_3D="0.15" conic="0.1" '
            'layered_spiral="0.1" flower="0.15" loonie_3D="0.15" epispiral_wf="0.1" '
            'waves2_wf="0.15" waves4_wf="0.25" waves4_wf_dampx="-0.05" waves4_wf_dampy="0.04" '
            'post_julia3Dq="0.3" post_julia3Dq_power="3"',
            1,
        )
        .replace(
            '</flame>',
            '  <xform weight="0.4" color="0.6" coefs="0.6 0 0 0.6 0.1 -0.1" pre_blur="0.1" lazysensen="0.7" post_spin_z="0.2" />\n</flame>',
            1,
        )
    )
    if 'gamma="0"' not in pack_a_xml or 'lazysensen="0.7"' not in pack_a_xml:
        raise oracle.OracleError("v2p3: missing pack-a fixture anchor")
    pack_a = run_ord("pack-a", pack_a_xml)
    if pack_a[0] == tr_base[0] or pack_a[1] == tr_base[1]:
        raise oracle.OracleError("v2p3: pack-a must change both raster and RGB")

    # 3b. tqmirror_preset attribute-order invariance (preset before a vs a before preset, plus indexed tqmirror#1#).
    tq_order_1 = run_ord(
        "tqmirror-order-1",
        base_tr.replace('linear3D="0.75"', 'tqmirror="0.6" tqmirror_preset="1" tqmirror_a="0" tqmirror#1#="0.25" tqmirror#1#_a="0" tqmirror#1#_preset="2"', 1),
    )
    tq_order_2 = run_ord(
        "tqmirror-order-2",
        base_tr.replace('linear3D="0.75"', 'tqmirror="0.6" tqmirror_a="0" tqmirror_preset="1" tqmirror#1#="0.25" tqmirror#1#_preset="2" tqmirror#1#_a="0"', 1),
    )
    if tq_order_1 != tq_order_2:
        raise oracle.OracleError("v2p3: tqmirror preset/param XML order must be invariant")

    # 4. Pack B (ordinary, Wave 3B tail + Wave 3C + prepost_affine + tqmirror preset + generalized dc_perlin).
    pack_b_xml = (
        base_tr
        .replace(
            'linear3D="0.75"',
            'pre_sinusoidal3d="0.8" prepost_affine="0.7" prepost_affine_yaw="20" '
            'lissajous="0.15" cell="0.15" cell2="0.15" cell2_mirror_x="1" trade="0.15" '
            'yin_yang="0.15" splits3D="0.15" wdisc="0.15" hole="0.2" curve="0.15" '
            'log_tile2="0.1" cannabiscurve_wf="0.1" panorama1="0.15" blocky="0.15" rational3="0.15" '
            'post_mandelbox3d_crop="0.9" post_mandelbox3d_crop_iterations="4"',
            1,
        )
        .replace(
            'linear3D="1"',
            'dc_perlin="0.25" dc_perlin_shape="1" dc_perlin_map="2" tqmirror="0.3" tqmirror_preset="1" '
            'bubble_wf="0.15" waves23="0.15" power="0.1" parabola="0.1" onion="0.15" '
            'spirograph="0.1" octagon="0.15" octa_x="0.1" shredded="0.15" checks="0.15" '
            'fdisc="0.15" crop3D="0.8" crop3D_left="-2" crop3D_right="2" '
            'post_affine3D="0.9" post_affine3D_rotateZ="15"',
            1,
        )
    )
    pack_b = run_ord("pack-b", pack_b_xml)
    if pack_b[0] == tr_base[0] or pack_b[1] == tr_base[1]:
        raise oracle.OracleError("v2p3: pack-b must change both raster and RGB")

    # 5. Pack C (solid: post_colorscale_wf + PostDcPerlin (prio 1) + post_axis_symmetry_wf + bbox3D).
    solid_pack_xml = base_solid.replace(
        'linear3D="1"',
        'linear3D="0.6" bbox3D="0.4" post_colorscale_wf="0.5" post_colorscale_wf_scale_z="0.4" '
        'dc_perlin="0.3" dc_perlin_fx_priority="1" post_axis_symmetry_wf="0.4"',
        1,
    )
    if solid_pack_xml == base_solid:
        raise oracle.OracleError("v2p3: missing solid fixture anchor")
    run_solid("pack-c", solid_pack_xml)

    # 6. Fail-closed negative controls.
    for tag, bad_xml, needle in [
        ("phoenix-no-power", base_tr.replace('linear3D="0.75"', 'phoenix_julia="0.5"', 1), "phoenix_julia_power"),
        ("julian3dx-no-power", base_tr.replace('linear3D="0.75"', 'julian3Dx="0.5"', 1), "julian3Dx_power"),
        ("post-julia3dq-no-power", base_tr.replace('linear3D="0.75"', 'post_julia3Dq="0.5"', 1), "post_julia3Dq_power"),
        ("cam-zdimish-nonzero", base_tr.replace('scale="50"', 'scale="50" cam_zdimish="0.5"', 1), "cam_zdimish"),
        ("cam-dof-param6-active", base_tr.replace('scale="50"', 'scale="50" cam_dof="0.1" cam_dof_param6="0.5"', 1), "cam_dof_param6"),
        ("ambiguous-cpow-r", base_tr.replace('linear3D="0.75"', 'cpow="0.3" cpow3="0.3" cpow_r="1.1"', 1), "ambiguous cpow_r"),
        ("cpow1-d-rejected", base_tr.replace('linear3D="0.75"', 'cpow#1#="0.3" cpow#1#_d="0.9" cpow3="0.4"', 1), "cpow#1#_d"),
        ("lazysensen-mixed-normal", base_tr.replace('linear3D="0.75"', 'polar="0.5" lazysensen="0.5"', 1), "lazysensen"),
    ]:
        bad = work / f"v2p3-bad-{tag}.flame"
        bad.write_text(bad_xml, encoding="utf-8")
        proc = _run_cmd([str(capture_bin), str(bad), str(work / f"v2p3-bad-{tag}-out"), *args], cwd=oracle.ROOT, check=False, capture_output=True, text=True, timeout=60)
        if proc.returncode == 0 or needle not in (proc.stderr or ""):
            raise oracle.OracleError(f"v2p3-{tag}: expected failure containing {needle!r}, rc={proc.returncode}, stderr={proc.stderr!r}")

    print("v2-pr3-parity-2150: inert attrs, gamma=0, tqmirror order invariance, 76 variations + dc_perlin (normal/post) + solid pack match 2x Java and fail closed", flush=True)
    return {"status": "passed", "scenes": ["inert-attrs", "gamma-zero", "pack-a", "tqmirror-order-1", "tqmirror-order-2", "pack-b", "solid-pack-c"], "negative_controls": 8}


def check_v3_pr3_parity_2300(probe_pool, work, capture_bin):
    """Verify PR 3 parity wave: inert attrs, X_AXIS/Y_AXIS, CYCLIC, <color> palettes, solid GRADIENT_2X2, full subflame_wf_color_mode, enforced priorities, and 81 deterministic variations."""
    args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--corpus"]
    solid_args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid"]
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")

    def run_ord(tag, xml):
        src = work / f"v3p3-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"v3p3-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"v3p3-{tag}: Java repeat differed")
        rust = work / f"v3p3-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"v3p3-{tag}: Rust differed from Java")
        return j_caps[0]

    def run_solid(tag, xml):
        src = work / f"v3p3-solid-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"v3p3-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"v3p3-solid-{tag}: Java repeat differed")
        rust = work / f"v3p3-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"v3p3-solid-{tag}: Rust differed from Java")
        return j_caps[0]

    tr_base = run_ord("base", base_tr)

    # 1. Inert legacy root attributes must match baseline byte-for-byte.
    inert_xml = base_tr.replace(
        'scale="50"',
        'scale="50" gradient_mod_shift="0.25" shading_blurRadius="2" shading_ambient="0.3" image_mix_value="0.5"',
        1,
    )
    if run_ord("inert-attrs", inert_xml) != tr_base:
        raise oracle.OracleError("v3p3: inert attrs must match baseline byte-for-byte")

    # 2. X_AXIS + CYCLIC + Apophysis <color> entries (half populated, half unset black) + Y_AXIS.
    pal_start = base_tr.index("<palette ")
    pal_end = base_tr.index("</palette>") + len("</palette>")
    color_tags = "\n  ".join(
        f'<color index="{i}" rgb="{(i * 3) % 256} {(255 - i) % 256} {(i * 5 + 40) % 256}" />'
        for i in range(0, 256, 2)
    )
    axis_color_xml = (
        base_tr[:pal_start]
        + color_tags
        + base_tr[pal_end:]
    ).replace(
        'scale="50"',
        'scale="50" post_symmetry_type="X_AXIS" post_symmetry_distance="0.9" post_symmetry_rotation="12"',
        1,
    ).replace(
        'color="0.1"',
        'color="0.2" symmetry="0.35" color_type="CYCLIC"',
        1,
    )
    axis_x = run_ord("xaxis-cyclic-color", axis_color_xml)
    if axis_x[0] == tr_base[0] or axis_x[1] == tr_base[1]:
        raise oracle.OracleError("v3p3: X_AXIS + CYCLIC + <color> must change raster and RGB")
    axis_y = run_ord("yaxis", axis_color_xml.replace('post_symmetry_type="X_AXIS"', 'post_symmetry_type="Y_AXIS"', 1))
    if axis_y[0] == axis_x[0] or axis_y[1] == axis_x[1]:
        raise oracle.OracleError("v3p3: Y_AXIS must differ from X_AXIS")

    # 3. Full subflame_wf_color_mode (-2 CM_FLAME, 1 CM_RED, 4 CM_BRIGHTNESS) + inline smooth_gradient="1" on ordinary flame.
    leaf_xml = (
        '<flame name="leaf" version="JWildfire 9.20" size="64 64" center="0 0" scale="20" preserve_z="1" '
        'smooth_gradient="1" oversample="1" filter="0.4" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01">\n'
        '  <xform weight="0.6" color="0.15" symmetry="0.2" linear3D="0.7" spherical="0.3" coefs="0.8 -0.2 0.2 0.8 0.1 -0.15" />\n'
        '  <xform weight="0.4" color="0.85" symmetry="0.1" linear3D="0.9" coefs="0.6 0.1 -0.1 0.6 -0.2 0.2" />\n'
        '  <palette count="256" format="RGB">' + ("ff4020" * 128 + "20c0ff" * 128) + '</palette>\n'
        '</flame>'
    )
    leaf_hex = leaf_xml.encode("utf-8").hex().upper()
    sf_cm_flame = run_ord(
        "sf-cm-flame",
        base_tr.replace(
            'linear3D="0.75" bubble="0.25"',
            f'subflame_wf="0.85" subflame_wf_scale="0.8" subflame_wf_color_mode="-2" subflame_wf_flame="{leaf_hex}"',
            1,
        ),
    )
    sf_cm_red = run_ord(
        "sf-cm-red",
        base_tr.replace(
            'linear3D="0.75" bubble="0.25"',
            f'subflame_wf="0.85" subflame_wf_scale="0.8" subflame_wf_color_mode="1" subflame_wf_flame="{leaf_hex}"',
            1,
        ),
    )
    sf_cm_bright = run_ord(
        "sf-cm-bright",
        base_tr.replace(
            'linear3D="0.75" bubble="0.25"',
            f'subflame_wf="0.85" subflame_wf_scale="0.8" subflame_wf_color_mode="4" subflame_wf_flame="{leaf_hex}"',
            1,
        ),
    )
    if sf_cm_flame[1] == sf_cm_bright[1] or sf_cm_red[1] == sf_cm_bright[1]:
        raise oracle.OracleError("v3p3: subflame_wf_color_mode -2, 1, and 4 must differ in RGB")

    # 4. Pack A (ordinary): Wave A enforced priorities + complex/stateful Wave B/C variations.
    pack_a_xml = (
        base_tr
        .replace(
            'linear3D="0.75" bubble="0.25"',
            'spherical="0.2" spherical_fx_priority="-1" '
            'mandelbrot="0.15" mandelbrot_iter="30" mandelbrot_max_points="500" mandelbrot_seed="9" '
            'primitives_wf="0.15" primitives_wf_shape="2" primitives_wf_filled="1" '
            'pixel_flow="0.15" pixel_flow_seed="5" hypertile3Db="0.1" hypertile3D2b="0.1" '
            'glitchy1="0.1" glitchy2="0.1" pRose3D="0.15" pRose3D_k="4" '
            'checkerboard_wf="0.15" checkerboard_wf_checker_color1="0.2" checkerboard_wf_checker_color2="0.8" '
            'checkerboard_wf_side_color="0.5" checkerboard_wf_checker_size="0.25" '
            'juliascope3Db="0.1" juliascope3Db_power="3" vibration2="0.1" '
            'dc_gnarly="0.1" dc_gnarly_mode="8" dc_kaleidotile="0.1" ngon="0.1" gridout3D="0.1" '
            'mobius3D_with_inverse="0.15" mobius3D_with_inverse_fx_priority="-1" '
            'mobiq="0.2" mobiq_fx_priority="1"',
            1,
        )
        .replace(
            'linear3D="1"',
            'linear3D="0.4" rhodonea="0.15" hourglass3D="0.15" hourglass3D_maxheight="2.5" '
            'jubiQ="0.15" jubiQ_power="3" exp_multi="0.1" curliecue2="0.1" curliecue2_seed="11" '
            'whitney_umbrella="0.1" cosq="0.1" npolar="0.1" cylinder2="0.1" apollony="0.1" '
            'panorama2="0.1" coth="0.08" bi_linear="0.1" dc_linear="0.1" julia3Dq="0.1" julia3Dq_power="3" '
            'rings2="0.1" jac_sn="0.1" fibonacci2="0.1" stwin="0.1" '
            'post_mandelbox3d_crop="0.9" post_mandelbox3d_crop_fx_priority="0" post_mandelbox3d_crop_iterations="3" '
            'post_bwraps2="0.8"',
            1,
        )
    )
    pack_a = run_ord("pack-a", pack_a_xml)
    if pack_a[0] == tr_base[0] or pack_a[1] == tr_base[1]:
        raise oracle.OracleError("v3p3: pack-a must change raster and RGB")

    # 5. Pack B (ordinary): remaining Wave C + D deterministic variations (incl. atanMode/atanStretch aliases).
    pack_b_xml = (
        base_tr
        .replace(
            'linear3D="0.75" bubble="0.25"',
            'pre_rotate_x="0.2" pre_rotate_y="-0.15" pre_disc3d="0.2" '
            'tangent3D="0.08" rays3="0.08" sinh="0.1" colorscale_wf="0.1" ennepers="0.1" log_apo="0.1" '
            'rose_wf="0.1" csch="0.08" atan="0.15" atanMode="1" atanStretch="1.3" '
            'bent2="0.1" blade="0.1" bulge="0.1" cone="0.1" cosine="0.1" cot="0.08" coshq="0.08" '
            'edisc="0.1" ex="0.1" exp="0.08" exponential="0.08" fan="0.1" flipy="0.1" idisc="0.1" ovoid="0.1"',
            1,
        )
        .replace(
            'linear3D="1"',
            'popcorn2="0.1" popcorn2_3D="0.1" hypertile="0.1" hypertile1="0.1" hypertile2="0.1" '
            'hypertile3D="0.1" mcarpet="0.1" bsplit="0.1" arcsinh="0.1" arcsech2="0.1" '
            'coth2_bs="0.08" exp2_bs="0.08" disc3="0.1" disc3d="0.1" '
            'sqrt_acosh="0.1" sqrt_asinh="0.1" sqrt_asech="0.1" sec2_bs="0.08" twintrian="0.1"',
            1,
        )
    )
    pack_b = run_ord("pack-b", pack_b_xml)
    if pack_b[0] == tr_base[0] or pack_b[1] == tr_base[1]:
        raise oracle.OracleError("v3p3: pack-b must change raster and RGB")

    # 6. Solid Pack C: non-black GRADIENT_2X2 & GRADIENT_2X2_C + CYCLIC + subflame_wf CM_FLAME + enforced pre mobiq / post mobius3D_with_inverse + Wave B/C solid variations.
    solid_pack_xml = (
        base_solid
        .replace(
            'background="0.2 0.51 0.9" background_type="SINGLE_COLOR"',
            'background_type="GRADIENT_2X2" background_ul="0.15 0.25 0.45" background_ur="0.4 0.1 0.3" '
            'background_ll="0.05 0.35 0.2" background_lr="0.5 0.45 0.15"',
            1,
        )
        .replace(
            'linear3D="1"',
            f'mobiq="0.15" mobiq_fx_priority="-1" linear3D="0.5" primitives_wf="0.2" primitives_wf_shape="1" '
            f'pRose3D="0.15" pRose3D_k="4" hourglass3D="0.15" hourglass3D_maxheight="2.0" '
            f'subflame_wf="0.2" subflame_wf_color_mode="-2" subflame_wf_flame="{leaf_hex}" '
            f'mobius3D_with_inverse="0.15" mobius3D_with_inverse_fx_priority="1" '
            f'post_bwraps2="0.9"',
            1,
        )
        .replace('color="0.1"', 'color="0.1" color_type="CYCLIC"', 1)
    )
    if 'GRADIENT_2X2' not in solid_pack_xml or 'post_bwraps2="0.9"' not in solid_pack_xml or 'CYCLIC' not in solid_pack_xml:
        raise oracle.OracleError("v3p3: missing solid fixture anchor")
    run_solid("pack-c", solid_pack_xml)
    solid_pack_c2_xml = solid_pack_xml.replace(
        'background_type="GRADIENT_2X2"',
        'background_type="GRADIENT_2X2_C" background_cc="0.6 0.2 0.35"',
        1,
    )
    run_solid("pack-c-2x2c", solid_pack_c2_xml)

    # 7. Fail-closed negative controls.
    for tag, bad_xml, needle in [
        ("prose3d-no-k", base_tr.replace('linear3D="0.75"', 'pRose3D="0.5"', 1), "pRose3D_k"),
        ("checkerboard-no-colors", base_tr.replace('linear3D="0.75"', 'checkerboard_wf="0.5"', 1), "checkerboard_wf"),
        ("checkerboard-tiny-size", base_tr.replace('linear3D="0.75"', 'checkerboard_wf="0.5" checkerboard_wf_checker_color1="0.1" checkerboard_wf_checker_color2="0.2" checkerboard_wf_side_color="0.3" checkerboard_wf_checker_size="1e-12"', 1), "checkerboard_wf_checker_size"),
        ("juliascope3db-no-power", base_tr.replace('linear3D="0.75"', 'juliascope3Db="0.5"', 1), "juliascope3Db_power"),
        ("hourglass3d-no-maxh", base_tr.replace('linear3D="0.75"', 'hourglass3D="0.5"', 1), "hourglass3D_maxheight"),
        ("jubiq-no-power", base_tr.replace('linear3D="0.75"', 'jubiQ="0.5"', 1), "jubiQ_power"),
        ("julia3dq-no-power", base_tr.replace('linear3D="0.75"', 'julia3Dq="0.5"', 1), "julia3Dq_power"),
        ("mandelbrot-iter-cap", base_tr.replace('linear3D="0.75"', 'mandelbrot="0.5" mandelbrot_iter="10001"', 1), "mandelbrot_iter"),
        ("mandelbrot-agg-points", base_tr.replace('linear3D="0.75"', 'mandelbrot="0.5" mandelbrot_max_points="60000" mandelbrot#1#="0.5" mandelbrot#1#_max_points="60000"', 1), "aggregate mandelbrot_max_points"),
        ("color-oob", axis_color_xml.replace('index="254"', 'index="256"', 1), "color index out of range"),
        ("color-adjacent", axis_color_xml.replace('<color index="0" rgb="0 255 40" />\n  <color index="2"', '<color index="0" rgb="0 255 40" /><color index="2"', 1), "adjacent color elements"),
        ("orphan-atan-alias", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" atanMode="1"', 1), "atan parameters require an atan variation"),
        ("orphan-pflow-alias", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" angle="45"', 1), "pixel_flow parameters require a pixel_flow variation"),
        ("inert-noncanon", base_tr.replace('scale="50"', "scale='50' gradient_mod_shift='0.2'", 1), "gradient_mod_shift requires canonical double-quoted attributes"),
    ]:
        bad = work / f"v3p3-bad-{tag}.flame"
        bad.write_text(bad_xml, encoding="utf-8")
        proc = _run_cmd([str(capture_bin), str(bad), str(work / f"v3p3-bad-{tag}-out"), *args], cwd=oracle.ROOT, check=False, capture_output=True, text=True, timeout=60)
        if proc.returncode != 21 or needle not in (proc.stderr or "") or list(work.glob(f"v3p3-bad-{tag}-out.*")):
            raise oracle.OracleError(f"v3p3-{tag}: expected rc=21 containing {needle!r}, rc={proc.returncode}, stderr={proc.stderr!r}")

    print("v3-pr3-parity-2300: inert attrs, X_AXIS/Y_AXIS, CYCLIC, <color>, solid GRADIENT_2X2, full subflame_wf_color_mode, enforced priorities, and 81 variations match 2x Java and fail closed", flush=True)
    return {"status": "passed", "scenes": ["inert-attrs", "xaxis-cyclic-color", "yaxis", "sf-cm-flame", "sf-cm-bright", "pack-a", "pack-b", "solid-pack-c"], "negative_controls": 10}


def check_v4_pr1_parity_2450(probe_pool, work, capture_bin):
    """Verify v4 PR 1 parity wave: spatial kernels HERMITE/BSPLINE/CATROM/SINEPOW10, inert attrs, generalized priorities, bgxform, cam_dof_area, and 85 deterministic variations."""
    args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--corpus"]
    solid_args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid"]
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")

    def run_ord(tag, xml):
        src = work / f"v4p1-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"v4p1-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"v4p1-{tag}: Java repeat differed")
        rust = work / f"v4p1-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"v4p1-{tag}: Rust differed from Java")
        return j_caps[0]

    def run_solid(tag, xml):
        src = work / f"v4p1-solid-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"v4p1-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"v4p1-solid-{tag}: Java repeat differed")
        rust = work / f"v4p1-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"v4p1-solid-{tag}: Rust differed from Java")
        return j_caps[0]

    tr_base = run_ord("base", base_tr)

    # 1. Wave A: inert root/xform attrs must match baseline byte-for-byte; HERMITE/BSPLINE/CATROM/SINEPOW10 match 2x Java.
    inert_xml = (
        base_tr
        .replace(
            'scale="50"',
            'scale="50" bpm="120" cam_zdimcolor="0 0 0" cam_zdimdist="1.5" shading_lightPosX_0="0.5"',
            1,
        )
        .replace('linear3D="0.75"', 'linear3D="0.75" mirror_pre_post_translations="1"', 1)
    )
    if run_ord("inert-attrs", inert_xml) != tr_base:
        raise oracle.OracleError("v4p1: inert attrs must match baseline byte-for-byte")

    mitchell_075_xml = base_tr.replace('filter="0.0"', 'filter="0.75" filter_kernel="MITCHELL"', 1)
    if mitchell_075_xml == base_tr:
        raise oracle.OracleError("v4p1: missing filter=\"0.0\" anchor in translation-only.flame")
    mitchell_075 = run_ord("kernel-mitchell-ref", mitchell_075_xml)
    for k in ("HERMITE", "BSPLINE", "CATROM", "SINEPOW10"):
        k_xml = base_tr.replace(
            'filter="0.0"',
            f'filter="0.75" filter_kernel="{k}"',
            1,
        )
        if k_xml == base_tr:
            raise oracle.OracleError(f"v4p1: missing filter anchor for {k}")
        k_cap = run_ord(f"kernel-{k.lower()}", k_xml)
        if k_cap[1] == mitchell_075[1]:
            raise oracle.OracleError(f"v4p1: kernel {k} must change RGB vs MITCHELL")

    # Small adaptive filter threshold controls on each side of filter_radius + 0.25 == 0.5 (0.20 vs 0.30).
    for tag, rad in (("adaptive-020", "0.2"), ("adaptive-030", "0.3")):
        a_xml = base_tr.replace(
            'filter="0.0"',
            f'filter="{rad}" filter_kernel="MITCHELL_SINEPOW" filter_type="ADAPTIVE" filter_sharpness="4.0" filter_low_density="0.025"',
            1,
        )
        if a_xml == base_tr:
            raise oracle.OracleError(f"v4p1: missing filter anchor for {tag}")
        run_ord(tag, a_xml)

    # 2. Wave B1/B2/B3 Pack A (ordinary): generalized priorities + Wave B1 variations.
    pack_a_xml = (
        base_tr
        .replace(
            'linear3D="0.75" bubble="0.25"',
            'pre_blur="0.1" pre_blur_fx_priority="0" '
            'attractor_flow="0.2" ho="0.15" xheart="0.1" stripes="0.1" '
            'roundspher3D="0.1" oscilloscope="0.1" oscilloscope2="0.1" minkQM="0.1" '
            'invpolar="0.1" crop_triangle="0.1" crop_vesica="0.1" circleLinear="0.1" '
            'svf="0.1" gdoffs="0.1" dc_bubble="0.1" ePush="0.1" eMod="0.1" '
            'post_bulbtorus_crop="0.9" post_dcztransl="0.5"',
            1,
        )
        .replace(
            'linear3D="1"',
            'linear3D="0.3" inflateZ_6="0.1" barycentroid="0.1" heart_wf="0.1" '
            'tancos="0.1" squirrel="0.1" wedge_julia="0.1" wedge_sph="0.1" '
            'tile_reverse="0.1" pointgrid_wf="0.1" wallpaper_js="0.1" tanhq="0.1" '
            'hypershift2="0.1" ztwister="0.1" combimirror="0.1" super_shape="0.1" '
            'projective="0.1" sqrt_acosech="0.08" sqrt_acoth="0.08" lace_js="0.1" '
            'hex_modulus="0.1" lozi="0.1" dinis_surface_wf="0.1" deltaA="0.1" '
            'waves42="0.1" anamorphcyl="0.1" stripfit="0.1" blur_zoom="0.1" '
            'post_log_tile2="0.5" post_log_tile2_fx_priority="-1"',
            1,
        )
    )
    pack_a = run_ord("pack-a", pack_a_xml)
    if pack_a[0] == tr_base[0] or pack_a[1] == tr_base[1]:
        raise oracle.OracleError("v4p1: pack-a must change raster and RGB")

    # 3. Wave B2/B3 Pack B (ordinary): subflame variants, crackle/cut/truchet/crop/fract_salamander/linearT.
    leaf_xml = (
        '<flame name="leaf" version="JWildfire 9.20" size="64 64" center="0 0" scale="20" preserve_z="1" '
        'oversample="1" filter="0.4" quality="1" background="0 0 0" brightness="4" gamma="4" gamma_threshold="0.01">\n'
        '  <xform weight="1" color="0.4" symmetry="0.1" linear3D="0.8" spherical="0.2" coefs="0.7 -0.2 0.2 0.7 0.1 -0.1" />\n'
        '  <palette count="256" format="RGB">' + ("ff6020" * 128 + "20a0ff" * 128) + '</palette>\n'
        '</flame>'
    )
    leaf_hex = leaf_xml.encode("utf-8").hex().upper()
    pack_b_xml = (
        base_tr
        .replace(
            'linear3D="0.75" bubble="0.25"',
            f'pre_stabilize="0.2" pre_stabilize_seed="19" pre_stabilize_n="8" '
            f'pre_subflame_wf="0.3" pre_subflame_wf_flame="{leaf_hex}" '
            f'hexnix3D="0.15" dc_crackle_wf="0.15" dc_cracklep_wf="0.15" '
            f'chaosCubes="0.15" polySurf="0.15" hexes="0.15" truchet_fill="0.15" '
            f'truchet_hex_fill="0.15" mandelbox2D="0.15" hypercrop="0.15" '
            f'post_asurf_crop="0.9" post_crop_polygon="0.9"',
            1,
        )
        .replace(
            'linear3D="1"',
            f'linear3D="0.25" ringsubflame="0.2" ringsubflame_flame="{leaf_hex}" '
            f'minkowskope="0.1" blur_circle="0.1" glynnSim1="0.1" glynnSim2B="0.1" '
            f'superShape3d="0.1" cubic3D="0.1" cubicLattice_3D="0.1" cloverleaf_wf="0.1" '
            f'whirligig="0.1" busybrad="0.1" cut_hexdots="0.1" cut_wood="0.1" '
            f'cut_tileillusion="0.1" fract_salamander_wf="0.1" '
            f'crop_polygon="0.1" linearT="0.1" cut_2ewangtile="0.1" cut_alientext="0.1" '
            f'truchet_hex_crop="0.1" truchet2="0.1"',
            1,
        )
    )
    pack_b = run_ord("pack-b", pack_b_xml)
    if pack_b[0] == tr_base[0] or pack_b[1] == tr_base[1]:
        raise oracle.OracleError("v4p1: pack-b must change raster and RGB")

    # 4. Solid Pack C: CATROM oversample + active new_dof with cam_dof_area > 1 + Wave B1/B2/B3 solid variations.
    solid_pack_xml = (
        base_solid
        .replace(
            'oversample="1" filter="1.0"',
            'oversample="2" filter="0.8" filter_kernel="CATROM" new_dof="1" cam_dof="0.02" cam_dof_area="1.5"',
            1,
        )
        .replace(
            'linear3D="1"',
            'linear3D="0.3" ho="0.15" tanhq="0.15" hexnix3D="0.15" '
            'dc_cracklep_wf="0.15" chaosCubes="0.15" superShape3d="0.15" '
            'linearT="0.15" truchet2="0.15" post_bulbtorus_crop="0.9"',
            1,
        )
    )
    if 'filter_kernel="CATROM"' not in solid_pack_xml or 'post_bulbtorus_crop="0.9"' not in solid_pack_xml:
        raise oracle.OracleError("v4p1: missing solid fixture anchor")
    run_solid("pack-c", solid_pack_xml)

    # 5. Fail-closed negative controls.
    for tag, bad_xml, needle in [
        ("y-no-hypergon", base_tr.replace('linear3D="0.75"', 'y="0.5"', 1), "y_hypergon"),
        ("pre-stabilize-no-seed", base_tr.replace('linear3D="0.75"', 'pre_stabilize="0.5" linear3D="0.75"', 1), "pre_stabilize_seed"),
        ("mandelbox2d-iter-cap", base_tr.replace('linear3D="0.75"', 'mandelbox2D="0.5" mandelbox2D_iterations="1001"', 1), "mandelbox2D_iterations"),
        ("dla-wf-refused", base_tr.replace('linear3D="0.75"', 'dla_wf="0.5"', 1), "unsupported xform attribute: dla_wf"),
        ("unknown-spaced-attr", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" hourglass_pinch z="0"', 1), "expected '='"),
        ("bad-priority-2", base_tr.replace('linear3D="0.75"', 'ho="0.5" ho_fx_priority="2"', 1), "unsupported ho priority override"),
        ("noncanon-bpm", base_tr.replace('scale="50"', "scale='50' bpm='120'", 1), "bpm requires canonical double-quoted attributes"),
    ]:
        bad = work / f"v4p1-bad-{tag}.flame"
        bad.write_text(bad_xml, encoding="utf-8")
        proc = _run_cmd([str(capture_bin), str(bad), str(work / f"v4p1-bad-{tag}-out"), *args], cwd=oracle.ROOT, check=False, capture_output=True, text=True, timeout=60)
        if proc.returncode != 21 or needle not in (proc.stderr or "") or list(work.glob(f"v4p1-bad-{tag}-out.*")):
            raise oracle.OracleError(f"v4p1-{tag}: expected rc=21 containing {needle!r}, rc={proc.returncode}, stderr={proc.stderr!r}")

    print("v4-pr1-parity-2450: spatial kernels, inert attrs, generalized priorities, and 85 variations match 2x Java and fail closed", flush=True)
    return {"status": "passed", "scenes": ["inert-attrs", "kernel-hermite", "kernel-bspline", "kernel-catrom", "kernel-sinepow10", "pack-a", "pack-b", "solid-pack-c"], "negative_controls": 7}


def check_o3_pr3_parity_1800(probe_pool, work, capture_bin):
    """Verify Option 3 PR 3: DISTANCE color_type, generalized prepost_circlize, PreMirror, inert is_looped, raised size/tone bounds, and 27 deterministic variations."""
    args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--corpus"]
    solid_args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid"]
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")

    def run_ord(tag, xml):
        src = work / f"o3p3-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"o3p3-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"o3p3-{tag}: Java repeat differed")
        rust = work / f"o3p3-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"o3p3-{tag}: Rust differed from Java")
        return j_caps[0], rust

    def run_solid(tag, xml):
        src = work / f"o3p3-solid-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"o3p3-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"o3p3-solid-{tag}: Java repeat differed")
        rust = work / f"o3p3-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"o3p3-solid-{tag}: Rust differed from Java")
        return j_caps[0], rust

    tr_base, _ = run_ord("base", base_tr)

    # 1. Inert is_looped="0"/"1" must produce byte-identical raster + RGB vs omitted.
    loop0_xml = base_tr.replace('scale="50"', 'scale="50" is_looped="0"', 1)
    loop1_xml = base_tr.replace('scale="50"', 'scale="50" is_looped="1"', 1)
    if loop0_xml == base_tr or loop1_xml == base_tr:
        raise oracle.OracleError("o3p3: missing is_looped fixture anchor")
    loop0, _ = run_ord("is-looped-0", loop0_xml)
    loop1, _ = run_ord("is-looped-1", loop1_xml)
    if loop0 != tr_base or loop1 != tr_base:
        raise oracle.OracleError("o3p3: inert is_looped must be byte-identical to omitted")

    # 2. Pack A (ordinary): 4K XML size + negative low_density_brightness + color_type="DISTANCE" + PreMirror (-1, with color_shift) +
    #    generalized prepost_circlize with pre_blur + jac_cn, xtrb (xform & finalxform-only circlize), squarize, dc_dmodulus (explicit + omitted angle),
    #    intersection, indexed linearT3D#1# with lT_powX alt param, starblur.
    pack_a_xml = (
        base_tr
        .replace('size="160 120"', 'size="2560 1440" low_density_brightness="-3.25" is_looped="0"', 1)
        .replace('scale="50"', 'scale="750"', 1)
        .replace(
            'linear3D="0.75"',
            'color_type="DISTANCE" pre_blur="0.15" post_mirror_wf="1.0" post_mirror_wf_fx_priority="-1" '
            'post_mirror_wf_xcolorshift="0.25" '
            'prepost_circlize="0.35" prepost_circlize_n="5" prepost_circlize_rotation="20" '
            'jac_cn="0.25" jac_cn_k="0.4" squarize="0.2" dc_dmodulus="0.2" dc_dmodulus_angle="35" '
            'intersection="0.2" linearT3D#1#="0.2" lT_powX="1.25" starblur="0.15" starblur_power="6"',
            1,
        )
        .replace(
            'linear3D="1"',
            'xtrb="0.45" xtrb_power="3" xtrb_radius="1.1" xtrb_width="0.45" circlize2="0.2" circlize2_hole="0.1" '
            'murl="0.25" murl_c="0.25" murl_power="2.8" pre_boarders2="0.85" boarders2="0.2"',
            1,
        )
        .replace(
            '</flame>',
            '  <finalxform color="0" symmetry="1" prepost_circlize="0.3" coefs="1 0 0 1 0 0"/>\n</flame>',
            1,
        )
    )
    if 'xtrb="0.45"' not in pack_a_xml or 'jac_cn="0.25"' not in pack_a_xml:
        raise oracle.OracleError("o3p3: missing pack-a fixture anchor")
    pack_a, pack_a_pref = run_ord("pack-a", pack_a_xml)
    if pack_a[0] == tr_base[0] or pack_a[1] == tr_base[1]:
        raise oracle.OracleError("o3p3: pack-a must change raster and RGB")

    # 2b. Omitted dc_dmodulus_angle must match explicit dc_dmodulus_angle="45" in 2x Java and Rust.
    dmod_omitted, _ = run_ord("dmod-omitted", base_tr.replace('linear3D="0.75"', 'dc_dmodulus="0.6"', 1))
    dmod_45, _ = run_ord("dmod-45", base_tr.replace('linear3D="0.75"', 'dc_dmodulus="0.6" dc_dmodulus_angle="45"', 1))
    if dmod_omitted != dmod_45:
        raise oracle.OracleError("o3p3: omitted dc_dmodulus_angle must match explicit 45")

    # 2c. DISTANCE color_type on fallback-gradient-map layer must match 2x Java.
    fb_base = (oracle.ROOT / "fixtures/fallback-gradient-map.flame").read_text(encoding="utf-8")
    fb_dist_xml = fb_base.replace('<xform ', '<xform color_type="DISTANCE" ', 1)
    if fb_dist_xml == fb_base:
        raise oracle.OracleError("o3p3: missing fallback-gradient-map xform anchor")
    run_ord("fallback-distance", fb_dist_xml)

    # 3. Pack B (ordinary): crop, handkerchief, rays2, ortho, cylinder_apo, hyperbolic, tanh, eSwirl, butterfly3D,
    #    sphere_nja, post_heat, target, asteria, glynnSim3, juliaq, escher, dc_cylinder (with alt param).
    pack_b_xml = (
        base_tr
        .replace(
            'linear3D="0.75"',
            'rays2="0.15" handkerchief="0.2" ortho="0.2" ortho_in="0.5" ortho_out="-0.3" '
            'cylinder_apo="0.2" hyperbolic="0.15" tanh="0.2" eSwirl="0.35" eSwirl_in="0.34" eSwirl_out="-0.06" '
            'butterfly3D="0.2" sphere_nja="0.2" sphere_nja_stretch="1.2" '
            'post_heat="0.25" post_heat_theta_period="1.2" post_heat_theta_amp="0.3"',
            1,
        )
        .replace(
            'linear3D="1"',
            'crop="0.6" crop_left="-1.2" crop_right="1.2" crop_top="-1.2" crop_bottom="1.2" crop_scatter_area="0.2" '
            'target="0.25" target_even="0.4" target_odd="-0.3" target_size="0.9" '
            'asteria="0.2" asteria_alpha="0.3" glynnSim3="0.25" glynnSim3_thickness2="0.5" '
            'juliaq="0.25" juliaq_power="4" juliaq_divisor="2" escher="0.2" escher_beta="0.35" '
            'dc_cylinder="0.25" cyl_x="0.2" dc_cylinder_blur="0.6"',
            1,
        )
    )
    if 'crop="0.6"' not in pack_b_xml or 'eSwirl="0.35"' not in pack_b_xml:
        raise oracle.OracleError("o3p3: missing pack-b fixture anchor")
    pack_b, pack_b_pref = run_ord("pack-b", pack_b_xml)
    if pack_b[0] == tr_base[0] or pack_b[1] == tr_base[1]:
        raise oracle.OracleError("o3p3: pack-b must change raster and RGB")

    # 4. Solid control: DISTANCE color_type + generalized prepost_circlize + jac_cn + post_heat + linearT3D + sphere_nja.
    solid_off = base_solid.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', 1)
    solid_base, _ = run_solid("base", solid_off)
    solid_xml = solid_off.replace(
        'linear3D="1"',
        'color_type="DISTANCE" prepost_circlize="0.3" linearT3D="0.55" jac_cn="0.3" sphere_nja="0.35" '
        'post_heat="0.25" post_heat_r_period="1.4" post_heat_r_amp="0.2"',
        1,
    )
    solid_cap, solid_pref = run_solid("solid", solid_xml)
    if any(a == b for a, b in zip(solid_cap, solid_base)):
        raise oracle.OracleError("o3p3: solid pack must change raster and RGB")

    # 5. Fail-closed negative controls.
    for tag, bad_xml, diag in (
        ("xtrb-zero-power", base_tr.replace('linear3D="0.75"', 'xtrb="0.5" xtrb_power="0"', 1),
         b"xtrb_power must round to a nonzero integer"),
        ("xtrb-zero-radius", base_tr.replace('linear3D="0.75"', 'xtrb="0.5" xtrb_radius="0"', 1),
         b"xtrb_radius must be nonzero"),
        ("starblur-zero-power", base_tr.replace('linear3D="0.75"', 'starblur="0.5" starblur_power="0.1"', 1),
         b"starblur_power must round to a nonzero integer"),
        ("target-missing-param", base_tr.replace('linear3D="0.75"', 'target="0.5" target_even="0.1"', 1),
         b"missing target_odd"),
        ("juliaq-missing-power", base_tr.replace('linear3D="0.75"', 'juliaq="0.5"', 1),
         b"missing juliaq_power"),
        ("juliaq-zero-power", base_tr.replace('linear3D="0.75"', 'juliaq="0.5" juliaq_power="0.1"', 1),
         b"juliaq_power must round to a nonzero integer"),
        ("sphere-nja-zero-stretch", base_tr.replace('linear3D="0.75"', 'sphere_nja="0.5" sphere_nja_stretch="0"', 1),
         b"sphere_nja_stretch must be nonzero"),
        ("dc-cyl-bad-desc", base_tr.replace('linear3D="0.75"', 'dc_cylinder#1#="0.5" dc_cylinder#1#_description="G"', 1),
         b"invalid dc_cylinder_description hex"),
        ("premirror-noncanon", base_tr.replace('<xform ', '<xform\n  ', 1).replace('linear3D="0.75"', 'linear3D="0.75" post_mirror_wf="1" post_mirror_wf_fx_priority="-1"', 1),
         b"pre post_mirror_wf requires canonical double-quoted attributes"),
        ("dup-prepost-circlize", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" prepost_circlize="0.4" prepost_circlize#1#="0.2"', 1),
         b"multiple prepost_circlize variations on one transform are unsupported"),
        ("is-looped-bad", base_tr.replace('scale="50"', 'scale="50" is_looped="2"', 1),
         b"is_looped must be 0 or 1"),
        ("size-over-cap", base_tr.replace('size="160 120"', 'size="20000 120"', 1),
         b"invalid size, camera or tone settings"),
        ("post-brush-ext", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" post_brush_stroke_wf="0.5"', 1),
         b"unsupported xform attribute: post_brush_stroke_wf"),
        ("orphan-lt-pow", base_tr.replace('linear3D="0.75"', 'linear3D="0.75" lT_powX="1.2"', 1),
         b"linearT3D parameters require a linearT3D variation"),
    ):
        src = work / f"o3p3-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"o3p3-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"o3p3: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("O3 PR3 (DISTANCE, prepost_circlize, PreMirror, is_looped, size/tone, 27 deterministic vars): "
          "Rust matches 2x Java across 8 positive controls; 14 invalid controls rejected", flush=True)
    return {
        "pack_a_rgb_sha256": oracle.sha256_file(pack_a_pref.with_suffix(".rgb")),
        "pack_b_rgb_sha256": oracle.sha256_file(pack_b_pref.with_suffix(".rgb")),
        "solid_rgb_sha256": oracle.sha256_file(solid_pref.with_suffix(".rgb")),
    }


def check_o4_pr3_weighting_fields(probe_pool, work, capture_bin):
    """O4 PR3: unified procedural wfield_* weighting fields across ordinary, solid, finalxform, and staged variations."""
    args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--corpus"]
    solid_args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid"]
    base_tr = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8")
    base_solid = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")

    def run_ord(tag, xml):
        src = work / f"o4p3-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"o4p3-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"o4p3-{tag}: Java repeat differed")
        rust = work / f"o4p3-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".raster", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"o4p3-{tag}: Rust differed from Java")
        return j_caps[0], rust

    def run_solid(tag, xml):
        src = work / f"o4p3-solid-{tag}.flame"
        src.write_text(xml, encoding="utf-8")
        j_caps = []
        for rep in ("a", "b"):
            pref = work / f"o4p3-solid-{tag}-{rep}"
            probe_pool.run([str(src), str(pref), *solid_args], slot=rep)
            j_caps.append(tuple(pref.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")))
        if j_caps[0] != j_caps[1]:
            raise oracle.OracleError(f"o4p3-solid-{tag}: Java repeat differed")
        rust = work / f"o4p3-solid-{tag}-rust"
        _run_cmd([str(capture_bin), str(src), str(rust), *args], cwd=oracle.ROOT, check=True, timeout=180)
        cand = tuple(rust.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if cand != j_caps[0]:
            raise oracle.OracleError(f"o4p3-solid-{tag}: Rust differed from Java")
        return j_caps[0], rust

    tr_base, _ = run_ord("base", base_tr)

    # 1. Ordinary pack A: CELLULAR_NOISE (NATURAL + CELL_VALUE, POSITION, amount+color+jitter),
    #    SIMPLEX_NOISE (xform 2), WHITE_NOISE (xform 3), plus finalxform PERLIN_FRACTAL_NOISE (BILLOW).
    ord_a_xml = base_tr.replace(
        'linear3D="0.75"',
        'wfield_type="CELLULAR_NOISE" wfield_input="POSITION" wfield_noise_seed="2027" wfield_noise_frequency="1.4" '
        'wfield_cell_noise_dist_function="NATURAL" wfield_cell_noise_return_type="CELL_VALUE" '
        'wfield_var_amount_intensity="0.45" wfield_color_intensity="1.5" wfield_jitter_intensity="0.35" '
        'wfield_var_param1_intensity="0.5" wfield_var_param1_var_name="" wfield_var_param1_param_name="" '
        'linear3D="0.75"',
        1,
    ).replace(
        'linear3D="0.7"',
        'wfield_type="SIMPLEX_NOISE" wfield_input="AFFINE" wfield_noise_seed="42" wfield_noise_frequency="1.8" '
        'wfield_var_amount_intensity="0.4" wfield_color_intensity="1.2" linear3D="0.7"',
        1,
    ).replace(
        'linear3D="1"',
        'wfield_type="WHITE_NOISE" wfield_input="AFFINE" wfield_noise_seed="99" wfield_noise_frequency="2.0" '
        'wfield_var_amount_intensity="0.25" linear3D="1"',
        1,
    ).replace(
        '</flame>',
        '  <finalxform color="0.4" symmetry="0.5" coefs="1 0 0 1 0 0" '
        'wfield_type="PERLIN_FRACTAL_NOISE" wfield_input="AFFINE" wfield_noise_seed="77" wfield_noise_frequency="1.3" '
        'wfield_fract_noise_fract_type="BILLOW" wfield_fract_noise_octaves="4" wfield_fract_noise_gain="0.45" '
        'wfield_fract_noise_lacunarity="2.1" wfield_var_amount_intensity="0.35" wfield_color_intensity="1.1" '
        'linear3D="0.95"/>\n</flame>',
        1,
    )
    ord_a, ord_a_pref = run_ord("ord-a", ord_a_xml)
    if ord_a[0] == tr_base[0] or ord_a[1] == tr_base[1]:
        raise oracle.OracleError("o4p3: ordinary pack A must change raster and RGB")

    # 2. Ordinary pack B: VALUE_FRACTAL_NOISE (RIGID_MULTI) with init-cached-pAmount variations
    #    (elliptic, glynnia, loonie2, waffle, unpolar), native pre/post (pre_zscale, post_crop,
    #    post_ztranslate_wf), and enforced post (linear3D#1#_fx_priority="1", post_zscale_wf_fx_priority="1").
    ord_b_xml = base_tr.replace(
        'linear3D="0.75"',
        'wfield_type="VALUE_FRACTAL_NOISE" wfield_input="AFFINE" wfield_noise_seed="515" wfield_noise_frequency="1.6" '
        'wfield_fract_noise_fract_type="RIGID_MULTI" wfield_fract_noise_octaves="4" wfield_fract_noise_gain="0.5" '
        'wfield_fract_noise_lacunarity="2.0" wfield_var_amount_intensity="0.55" '
        'pre_zscale="0.85" elliptic="0.2" glynnia="0.2" loonie2="0.2" waffle="0.15" unpolar="0.2" '
        'linear3D#1#="0.2" linear3D#1#_fx_priority="1" post_zscale_wf="0.9" post_zscale_wf_fx_priority="1" '
        'post_crop="0.95" post_crop_left="-4" post_crop_right="4" post_crop_top="-4" post_crop_bottom="4" '
        'post_ztranslate_wf="0.15"',
        1,
    )
    ord_b, ord_b_pref = run_ord("ord-b", ord_b_xml)
    ord_b_off, _ = run_ord("ord-b-off", ord_b_xml.replace('wfield_var_amount_intensity="0.55"', 'wfield_var_amount_intensity="0"', 1))
    if ord_b[0] == ord_b_off[0] or ord_b[1] == ord_b_off[1]:
        raise oracle.OracleError("o4p3: toggling wfield_var_amount_intensity on pack B must change raster and RGB")

    # 3. Solid (FAST shadow): CELLULAR_NOISE (EUCLIDIAN + DISTANCE_SUB) + CUBIC_FRACTAL_NOISE (RIGID_MULTI).
    solid_base, _ = run_solid("base", base_solid)
    solid_wf_xml = base_solid.replace(
        'linear3D="1"',
        'wfield_type="CELLULAR_NOISE" wfield_input="AFFINE" wfield_noise_seed="1337" wfield_noise_frequency="1.5" '
        'wfield_cell_noise_dist_function="EUCLIDIAN" wfield_cell_noise_return_type="DISTANCE_SUB" '
        'wfield_var_amount_intensity="0.35" wfield_color_intensity="1.4" linear3D="1"',
        1,
    ).replace(
        'waves22="0.75"',
        'wfield_type="CUBIC_FRACTAL_NOISE" wfield_input="POSITION" wfield_noise_seed="303" wfield_noise_frequency="1.2" '
        'wfield_fract_noise_fract_type="RIGID_MULTI" wfield_fract_noise_octaves="3" '
        'wfield_jitter_intensity="0.3" waves22="0.75"',
        1,
    )
    solid_wf, solid_wf_pref = run_solid("solid", solid_wf_xml)
    if any(a == b for a, b in zip(solid_wf, solid_base)):
        raise oracle.OracleError("o4p3: solid weighting pack must change raster and RGB")

    # 4. Fail-closed negative controls.
    for tag, bad_xml, diag in (
        ("image-map", base_tr.replace('linear3D="0.75"', 'wfield_type="IMAGE_MAP" wfield_var_amount_intensity="0.5" linear3D="0.75"', 1),
         b"unsupported weighting field type: IMAGE_MAP"),
        ("bad-type", base_tr.replace('linear3D="0.75"', 'wfield_type="BOGUS_NOISE" linear3D="0.75"', 1),
         b"unsupported weighting field type: BOGUS_NOISE"),
        ("bad-input", base_tr.replace('linear3D="0.75"', 'wfield_type="VALUE_NOISE" wfield_input="WORLD" linear3D="0.75"', 1),
         b"unsupported weighting field input: WORLD"),
        ("bad-fractal", base_tr.replace('linear3D="0.75"', 'wfield_type="SIMPLEX_FRACTAL_NOISE" wfield_fract_noise_fract_type="BAD" linear3D="0.75"', 1),
         b"unsupported weighting field fractal type: BAD"),
        ("bad-octaves", base_tr.replace('linear3D="0.75"', 'wfield_type="SIMPLEX_FRACTAL_NOISE" wfield_fract_noise_octaves="33" wfield_var_amount_intensity="0.5" linear3D="0.75"', 1),
         b"unsupported weighting field octaves: 33"),
        ("bad-cell-dist", base_tr.replace('linear3D="0.75"', 'wfield_type="CELLULAR_NOISE" wfield_cell_noise_dist_function="LINF" linear3D="0.75"', 1),
         b"unsupported weighting field cellular distance function: LINF"),
        ("bad-cell-ret", base_tr.replace('linear3D="0.75"', 'wfield_type="CELLULAR_NOISE" wfield_cell_noise_return_type="NOISE_LOOKUP" linear3D="0.75"', 1),
         b"unsupported weighting field cellular return type: NOISE_LOOKUP"),
        ("bad-var-param", base_tr.replace('linear3D="0.75"', 'wfield_type="PERLIN_NOISE" wfield_var_param2_intensity="0.5" wfield_var_param2_var_name="linear3D" wfield_var_param2_param_name="amount" linear3D="0.75"', 1),
         b"unsupported active weighting field parameter target: linear3D.amount"),
        ("bad-freq", base_tr.replace('linear3D="0.75"', 'wfield_type="NONE" wfield_noise_frequency="1e40" linear3D="0.75"', 1),
         b"wfield_noise_frequency must fit Java float"),
        ("wfield-curve", base_tr.replace('linear3D="0.75"', 'wfield_type="PERLIN_NOISE" weightingFieldColorIntensityCurve_enabled="true" linear3D="0.75"', 1),
         b"unsupported xform attribute: weightingFieldColorIntensityCurve_enabled"),
        ("canonical-entity", base_tr.replace('linear3D="0.75"', 'wfield_type="VALUE&#95;NOISE" linear3D="0.75"', 1),
         b"weighting fields require canonical double-quoted attributes"),
        ("canonical-single-quote", base_tr.replace('linear3D="0.75"', "wfield_type='VALUE_NOISE' linear3D=\"0.75\"", 1),
         b"weighting fields require canonical double-quoted attributes"),
        ("canonical-space-eq", base_tr.replace('linear3D="0.75"', 'wfield_type = "VALUE_NOISE" linear3D="0.75"', 1),
         b"weighting fields require canonical double-quoted attributes"),
    ):
        src = work / f"o4p3-bad-{tag}.flame"
        src.write_text(bad_xml, encoding="utf-8")
        rej = work / f"o4p3-bad-{tag}-rust"
        res = _run_cmd([str(capture_bin), str(src), str(rej), *args],
                       cwd=oracle.ROOT, capture_output=True, timeout=120)
        if res.returncode != 21 or diag not in res.stderr or list(work.glob(rej.name + ".*")):
            raise oracle.OracleError(f"o4p3: must reject {tag} before writing output (rc={res.returncode}, stderr={res.stderr!r})")

    print("O4 PR3 (procedural wfield_* weighting fields): Rust matches 2x Java across 4 positive controls; 13 invalid controls rejected", flush=True)
    return {
        "ord_a_rgb_sha256": oracle.sha256_file(ord_a_pref.with_suffix(".rgb")),
        "ord_b_rgb_sha256": oracle.sha256_file(ord_b_pref.with_suffix(".rgb")),
        "solid_wf_rgb_sha256": oracle.sha256_file(solid_wf_pref.with_suffix(".rgb")),
    }


def check_solid(jdk, runtime_cp, work, export, rust_bins, probe_pool, workers):
    java = jdk["java"]
    capture_bin = rust_bins["capture_whole_render"]
    replay_bin = rust_bins["replay_solid_pixels"]
    direct_bin = rust_bins["check_direct_solid_geometry"]
    batches_bin = rust_bins["replay_java_solid_batches"]
    shading_bin = rust_bins["check_java_solid_shading"]
    scene = oracle.ROOT / "fixtures/solid-waves22.flame"
    bindings = struct.Struct(">5B12d")  # Five flags, ten fields, two visibility values.
    bits = struct.Struct(">5B12Q")
    header = struct.pack(">III", 164, 124, 2)
    results = {}
    results_lock = threading.Lock()

    def run(tag, source, expected_dims=(164, 124), expected_lights=2):
        prefix = work / f"solid-{tag}"
        slot = "b" if (tag == "b" or tag.endswith("-b") or tag == "no-shadows-repeat") else "a"
        probe_pool.run([
            str(source), str(prefix), str(WIDTH), str(HEIGHT),
            str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid",
        ], slot=slot)
        solid_path, rgb_path = prefix.with_suffix(".solid"), prefix.with_suffix(".rgb")
        solid, rgb = solid_path.read_bytes(), rgb_path.read_bytes()
        exp_w, exp_h = expected_dims
        exp_header = struct.pack(">III", exp_w, exp_h, expected_lights)
        row_struct = struct.Struct(f">5B{10 + expected_lights}d")
        if solid[:12] != exp_header or len(solid) != 12 + exp_w * exp_h * row_struct.size:
            raise oracle.OracleError(f"{tag}: unexpected solid raster layout")
        if len(rgb) != 3 * WIDTH * HEIGHT or not any(rgb):
            raise oracle.OracleError(f"{tag}: missing solid RGB")
        occupied = 0
        for row in row_struct.iter_unpack(memoryview(solid)[12:]):
            if any(flag > 1 for flag in row[:5]) or not all(map(math.isfinite, row[5:])):
                raise oracle.OracleError(f"{tag}: invalid solid bin")
            occupied += row[0]
        if not 0 < occupied < exp_w * exp_h:
            raise oracle.OracleError(f"{tag}: expected occupied and empty solid bins")
        with results_lock:
            results[tag] = {"input_sha256": oracle.sha256_file(source),
                            "solid_sha256": oracle.sha256_file(solid_path),
                            "rgb_sha256": oracle.sha256_file(rgb_path), "occupied": occupied}
        return solid, rgb

    raster, rgb = run("a", scene)
    if (raster, rgb) != run("b", scene):
        raise oracle.OracleError("solid-waves22: native raster or RGB differs across JVMs")
    text = scene.read_text(encoding="utf-8")
    for tag, old, new, fields in (
        ("mode-x", 'waves22_modex="1.7"', 'waves22_modex="0"', None),
        ("no-ao", 'sld_render_ao_enabled="1"', 'sld_render_ao_enabled="0"', {12}),
        ("no-shadows", 'sld_render_shadow_type="FAST"', 'sld_render_shadow_type="OFF"', {4, 15, 16}),
    ):
        if text.count(old) != 1:
            raise oracle.OracleError(f"{tag}: expected exactly one solid control setting")
        control = work / f"solid-{tag}.flame"
        control.write_text(text.replace(old, new), encoding="utf-8")
        candidate, pixels = run(tag, control)
        changed = set()
        for a, b in zip(bits.iter_unpack(memoryview(raster)[12:]),
                        bits.iter_unpack(memoryview(candidate)[12:]), strict=True):
            changed.update(i for i, (x, y) in enumerate(zip(a, b)) if x != y)
        if fields is None:
            if 0 not in changed or pixels == rgb:
                raise oracle.OracleError(f"{tag}: expected changed solid occupancy and RGB")
        elif changed != fields or pixels == rgb:
            raise oracle.OracleError(f"{tag}: expected changed solid fields {sorted(fields)} and different RGB; got fields {sorted(changed)}")
        print(f"solid-waves22 {tag}: changed fields {sorted(changed)} and decoded RGB", flush=True)
    print(f"solid-waves22: native raster ({results['a']['occupied']:,} occupied bins) and RGB match across JVMs", flush=True)
    # Use the repository-owned fixture: corpus originals stay external.
    explicit = work / "solid-no-shadows.flame"
    omitted = work / "solid-omitted-shadows.flame"
    omitted.write_text(text.replace(' sld_render_shadow_type="FAST"', '', 1), encoding="utf-8")
    native_off = run("no-shadows-repeat", explicit)
    if (results["no-shadows"]["solid_sha256"], results["no-shadows"]["rgb_sha256"]) != (
            results["no-shadows-repeat"]["solid_sha256"], results["no-shadows-repeat"]["rgb_sha256"]):
        raise oracle.OracleError("explicit OFF did not repeat across JVMs")
    if native_off != run("omitted-shadows", omitted):
        raise oracle.OracleError("omitted shadow mode does not match explicit OFF")
    if any(row[4] or row[15] or row[16] for row in bindings.iter_unpack(native_off[0][12:])):
        raise oracle.OracleError("unexpected shadow data for OFF")



    def rust_capture(source, prefix, **kwargs):
        return _run_cmd([str(capture_bin), str(source), str(prefix),
                         *map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS)), "--corpus"],
                        cwd=oracle.ROOT, timeout=120, **kwargs)

    for source in (explicit, omitted):
        prefix = work / (source.stem + "-rust")
        rust_capture(source, prefix, check=True)
        captured = tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb"))
        if captured != native_off:
            raise oracle.OracleError(f"{source.stem}: Rust solid raster or RGB differs from pinned Java")
    bogus = work / "solid-unsupported-bogus.flame"
    bogus.write_text(text.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="BOGUS"', 1),
                     encoding="utf-8")
    rejected = work / "solid-unsupported-bogus-rust"
    refusal = rust_capture(bogus, rejected, capture_output=True)
    if refusal.returncode != 21 or list(work.glob(rejected.name + ".*")):
        raise oracle.OracleError("unsupported BOGUS shadows must reject before writing output")
    print("solid-waves22 OFF and omitted: Rust matches Java raster and RGB", flush=True)
    unscaled_text = omitted.read_text(encoding="utf-8")
    explicit_off_text = explicit.read_text(encoding="utf-8")

    def hex_str(s):
        return s.encode("utf-8").hex().upper()

    def _solid_sec_0():
        scaled = work / "solid-pre-zscale.flame"
        scaled_text = unscaled_text.replace(
            'yzCoefs="1 0 0 1 0 2.4"',
            'yzCoefs="1 0 0 1 0 2.4" pre_zscale="0.5" pre_zscale_fx_priority="-1"', 1)
        if scaled_text == unscaled_text:
            raise oracle.OracleError("missing synthetic pre_zscale input anchor")
        scaled.write_text(scaled_text, encoding="utf-8")
        expected = run("pre-zscale-a", scaled)
        if expected != run("pre-zscale-b", scaled):
            raise oracle.OracleError("pre_zscale did not repeat across JVMs")
        if any(a == b for a, b in zip(expected, native_off)):
            raise oracle.OracleError("pre_zscale must change both raster and decoded RGB")
        prefix = work / "solid-pre-zscale-rust"
        rust_capture(scaled, prefix, check=True)
        if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != expected:
            raise oracle.OracleError("pre_zscale: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("priority", scaled_text.replace('pre_zscale_fx_priority="-1"', 'pre_zscale_fx_priority="0"'),
             b"unsupported pre_zscale priority override"),
            ("bad-shadow", scaled_text.replace('sld_render_enabled="1"',
                                        'sld_render_enabled="1" sld_render_shadow_type="BOGUS"'),
             b"unsupported solid shadow type"),
        ):
            source = work / f"solid-pre-zscale-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-pre-zscale-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"pre_zscale must reject unsupported {tag} before writing output")
        print("solid pre_zscale: Rust matches Java raster and RGB; priority and FAST rejected", flush=True)

    def _solid_sec_1():
        inflate = work / "solid-post-inflate-z.flame"
        inflate_text = unscaled_text.replace(
            'yzCoefs="1 0 0 1 0 2.4"',
            'yzCoefs="1 0 0 1 0 2.4" inflateZ_1="0.125" inflateZ_1_fx_priority="1"', 1)
        if inflate_text == unscaled_text:
            raise oracle.OracleError("missing synthetic inflateZ_1 input anchor")
        inflate.write_text(inflate_text, encoding="utf-8")
        expected = run("inflate-z-a", inflate)
        if expected != run("inflate-z-b", inflate) or any(a == b for a, b in zip(expected, native_off)):
            raise oracle.OracleError("inflateZ_1 must repeat across JVMs and change both raster and decoded RGB")
        prefix = work / "solid-post-inflate-z-rust"
        rust_capture(inflate, prefix, check=True)
        if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != expected:
            raise oracle.OracleError("inflateZ_1: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("priority", inflate_text.replace('inflateZ_1_fx_priority="1"', 'inflateZ_1_fx_priority="0"'),
             b"inflateZ_1 requires explicit post priority 1"),
            ("bad-shadow", inflate_text.replace('sld_render_enabled="1"',
                                         'sld_render_enabled="1" sld_render_shadow_type="BOGUS"'),
             b"unsupported solid shadow type"),
            ("weighted", inflate_text.replace('inflateZ_1="0.125"',
                                             'wfield_type="IMAGE_MAP" inflateZ_1="0.125"'),
             b"unsupported weighting field type: IMAGE_MAP"),
        ):
            source = work / f"solid-inflate-z-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-inflate-z-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"inflateZ_1 must reject unsupported {tag} before writing output")
        print("solid inflateZ_1: Rust matches Java raster and RGB; priority, FAST and weighting rejected", flush=True)

    def _solid_sec_2():
        blob3d = work / "solid-blob3d.flame"
        blob3d_text = unscaled_text.replace(
            'yzCoefs="1 0 0 1 0 2.4"',
            'yzCoefs="1 0 0 1 0 2.4" blob3D="0.25" blob3D_fx_priority="0" '
            'blob3D_low="0.2" blob3D_high="1.4" blob3D_waves="5.25"', 1)
        if blob3d_text == unscaled_text:
            raise oracle.OracleError("missing synthetic blob3D input anchor")
        blob3d.write_text(blob3d_text, encoding="utf-8")
        expected = run("blob3d-a", blob3d)
        if expected != run("blob3d-b", blob3d) or any(a == b for a, b in zip(expected, native_off)):
            raise oracle.OracleError("blob3D must repeat across JVMs and change both raster and decoded RGB")
        prefix = work / "solid-blob3d-rust"
        rust_capture(blob3d, prefix, check=True)
        if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != expected:
            raise oracle.OracleError("blob3D: Rust solid raster or RGB differs from pinned Java")
        blob3d_default = work / "solid-blob3d-default.flame"
        blob3d_default_text = unscaled_text.replace(
            'yzCoefs="1 0 0 1 0 2.4"',
            'yzCoefs="1 0 0 1 0 2.4" blob3D="0.25"', 1)
        blob3d_default.write_text(blob3d_default_text, encoding="utf-8")
        expected_default = run("blob3d-default-a", blob3d_default)
        if (expected_default != run("blob3d-default-b", blob3d_default)
                or any(a == b for a, b in zip(expected_default, native_off))
                or any(a == b for a, b in zip(expected_default, expected))):
            raise oracle.OracleError("blob3D defaults must repeat across JVMs and differ from baseline and custom params")
        prefix = work / "solid-blob3d-default-rust"
        rust_capture(blob3d_default, prefix, check=True)
        if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != expected_default:
            raise oracle.OracleError("blob3D defaults: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("priority", blob3d_text.replace('blob3D_fx_priority="0"', 'blob3D_fx_priority="-2"'),
             b"unsupported blob3D priority override"),
            ("bad-shadow", blob3d_text.replace('sld_render_enabled="1"',
                                         'sld_render_enabled="1" sld_render_shadow_type="BOGUS"'),
             b"unsupported solid shadow type"),
            ("weighted", blob3d_text.replace('blob3D="0.25"',
                                             'wfield_type="IMAGE_MAP" blob3D="0.25"'),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('yzCoefs="1 0 0 1 0 2.4"',
                                             'yzCoefs="1 0 0 1 0 2.4" blob3D_low="0.2"', 1),
             b"blob3D parameters require a blob3D variation"),
            ("final", unscaled_text.replace('</flame>',
                                            '  <finalxform color="0" symmetry="1" blob3D="0.25" coefs="1 0 0 1 0 0"/>\n</flame>', 1),
             b"blob3D requires a supported solid xform"),
        ):
            source = work / f"solid-blob3d-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-blob3d-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"blob3D must reject unsupported {tag} before writing output")
        print("solid blob3D: Rust matches Java raster and RGB; priority, FAST, weighting, orphan and final rejected", flush=True)

    def _solid_sec_3():
        # Material light_diff_func presets (COSA, COSA_SQUARE, COSA_HALVE, COSA_HALVE_SQUARE)
        # and morphed material interpolation in shadow-free solids.
        mat_template = unscaled_text.replace(
            'sld_render_enabled="1"',
            'sld_render_enabled="1" sld_render_material_count="2" '
            'sld_render_material_ambient0="0.4" sld_render_material_diffuse0="0.6" '
            'sld_render_material_phong0="0.8" sld_render_material_phong_size0="12.0" '
            'sld_render_material_phong_red0="1.0" sld_render_material_phong_green0="0.9" '
            'sld_render_material_phong_blue0="0.8" sld_render_material_refl_map_intensity0="0.5" '
            'sld_render_material_light_diif_func0="{func0}" '
            'sld_render_material_ambient1="0.3" sld_render_material_diffuse1="0.5" '
            'sld_render_material_phong1="0.7" sld_render_material_phong_size1="8.0" '
            'sld_render_material_phong_red1="0.8" sld_render_material_phong_green1="0.9" '
            'sld_render_material_phong_blue1="1.0" sld_render_material_refl_map_intensity1="0.45" '
            'sld_render_material_light_diif_func1="{func1}"',
            1,
        )
        if mat_template == unscaled_text:
            raise oracle.OracleError("missing synthetic light_diff_func anchor")
        preset_captures = {}
        for preset in ("COSA", "COSA_SQUARE", "COSA_HALVE", "COSA_HALVE_SQUARE"):
            src = work / f"solid-diff-{preset.lower()}.flame"
            src.write_text(mat_template.format(func0=preset, func1="COSA"), encoding="utf-8")
            exp = run(f"diff-{preset.lower()}-a", src)
            if exp != run(f"diff-{preset.lower()}-b", src):
                raise oracle.OracleError(f"light_diff_func {preset} did not repeat across JVMs")
            prefix = work / f"solid-diff-{preset.lower()}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"light_diff_func {preset}: Rust solid raster or RGB differs from pinned Java")
            preset_captures[preset] = exp
        presets = list(preset_captures)
        for idx, left in enumerate(presets):
            for right in presets[idx + 1:]:
                if preset_captures[left][0] != preset_captures[right][0]:
                    raise oracle.OracleError(f"light_diff_func {left} vs {right}: expected identical raster")
                if preset_captures[left][1] == preset_captures[right][1]:
                    raise oracle.OracleError(f"light_diff_func {left} vs {right}: expected distinct decoded RGB")
        # Exercise fractional-material morphing via pinned Java raster + Rust XML replay.
        morph_src = work / "solid-diff-morph.flame"
        morph_src.write_text(
            mat_template.replace("<xform ", '<xform material="0.5" material_speed="1.0" ').format(
                func0="COSA_SQUARE", func1="COSA_HALVE"),
            encoding="utf-8",
        )
        morph_java = run("diff-morph-a", morph_src)
        if morph_java != run("diff-morph-b", morph_src):
            raise oracle.OracleError("morphed light_diff_func did not repeat across JVMs")
        morph_raster = work / "solid-diff-morph-a.solid"
        morph_rgb = work / "solid-diff-morph-xml.rgb"
        subprocess.run([str(replay_bin),
                        "--flame", str(morph_src), str(morph_raster), str(morph_rgb)],
                       cwd=oracle.ROOT, check=True, timeout=120)
        if morph_rgb.read_bytes() != morph_java[1]:
            raise oracle.OracleError("morphed light_diff_func: XML-configured Rust replay differs from pinned Java RGB")
        for end_tag, f0, f1 in (("pure0", "COSA_SQUARE", "COSA_SQUARE"), ("pure1", "COSA_HALVE", "COSA_HALVE")):
            end_src = work / f"solid-diff-morph-{end_tag}.flame"
            end_src.write_text(
                mat_template.replace("<xform ", '<xform material="0.5" material_speed="1.0" ').format(func0=f0, func1=f1),
                encoding="utf-8",
            )
            end_rgb = work / f"solid-diff-morph-{end_tag}-xml.rgb"
            subprocess.run([str(replay_bin),
                            "--flame", str(end_src), str(morph_raster), str(end_rgb)],
                           cwd=oracle.ROOT, check=True, timeout=120)
            if end_rgb.read_bytes() == morph_java[1]:
                raise oracle.OracleError(f"morphed light_diff_func must differ from pure endpoint {end_tag}")
        # Verify OFF XML replay rejects a shadowed (FAST) raster before writing output.
        shadowed_replay_out = work / "solid-diff-off-shadowed-replay.rgb"
        shadowed_refusal = subprocess.run(
            [str(replay_bin),
             "--flame", str(work / "solid-diff-cosa_halve.flame"), str(work / "solid-a.solid"), str(shadowed_replay_out)],
            cwd=oracle.ROOT, capture_output=True, timeout=120,
        )
        if (shadowed_refusal.returncode == 0
                or b"unexpected shadow visibility in OFF-shadow solid raster" not in shadowed_refusal.stderr
                or shadowed_replay_out.exists()):
            raise oracle.OracleError("OFF XML replay must reject shadowed raster bins before writing output")
        for tag, invalid, diagnostic in (
            ("bad-shadow-square",
             mat_template.format(func0="COSA_SQUARE", func1="COSA").replace(
                 'sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("bad-shadow-halve",
             mat_template.format(func0="COSA_HALVE", func1="COSA").replace(
                 'sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("bad-shadow-halve-square",
             mat_template.format(func0="COSA_HALVE_SQUARE", func1="COSA").replace(
                 'sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("unknown",
             mat_template.format(func0="BOGUS", func1="COSA"),
             b"unsupported material light_diff_func"),
            ("refl-map",
             mat_template.format(func0="COSA_SQUARE", func1="COSA").replace(
                 'sld_render_material_refl_map_intensity0="0.5"',
                 'sld_render_material_refl_map_intensity0="0.5" sld_render_material_refl_map_filename0="env.png"', 1),
             b"reflection maps are unsupported"),
            ("orphan-no-count",
             unscaled_text.replace('sld_render_enabled="1"',
                                   'sld_render_enabled="1" sld_render_material_light_diif_func0="COSA_SQUARE"', 1),
             b"orphan material attribute exceeds sld_render_material_count"),
            ("orphan-count-1",
             unscaled_text.replace('sld_render_enabled="1"',
                                   'sld_render_enabled="1" sld_render_material_count="1" '
                                   'sld_render_material_light_diif_func0="COSA" '
                                   'sld_render_material_light_diif_func1="COSA_SQUARE"', 1),
             b"orphan material attribute exceeds sld_render_material_count"),
            ("orphan-refl-map",
             unscaled_text.replace('sld_render_enabled="1"',
                                   'sld_render_enabled="1" sld_render_material_count="1" '
                                   'sld_render_material_refl_map_filename1="env.png"', 1),
             b"orphan material attribute exceeds sld_render_material_count"),
        ):
            source = work / f"solid-diff-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-diff-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"light_diff_func must reject unsupported {tag} before writing output")
        print("solid light_diff_func: Rust matches Java for all 4 presets and morphed replay; "
              "FAST, unknown, orphan, reflection map and shadowed OFF replay rejected", flush=True)

    def _solid_sec_4():
        auger = work / "solid-auger.flame"
        auger_text = unscaled_text.replace(
            'yzCoefs="1 0 0 1 0 2.4"',
            'yzCoefs="1 0 0 1 0 2.4" auger="0.236" auger_fx_priority="-1" '
            'auger_freq="3.62" auger_weight="0.75" auger_sym="0.35" auger_scale="-11.86"', 1)
        if auger_text == unscaled_text:
            raise oracle.OracleError("missing synthetic auger input anchor")
        auger.write_text(auger_text, encoding="utf-8")
        expected = run("auger-a", auger)
        if expected != run("auger-b", auger) or any(a == b for a, b in zip(expected, native_off)):
            raise oracle.OracleError("auger must repeat across JVMs and change both raster and decoded RGB")
        prefix = work / "solid-auger-rust"
        rust_capture(auger, prefix, check=True)
        if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != expected:
            raise oracle.OracleError("auger: Rust solid raster or RGB differs from pinned Java")
        auger_default = work / "solid-auger-default.flame"
        auger_default_text = unscaled_text.replace(' preserve_z="1"', '', 1).replace(
            'yzCoefs="1 0 0 1 0 2.4"',
            'yzCoefs="1 0 0 1 0 2.4" auger="0.236" auger_fx_priority="-1"', 1)
        auger_default.write_text(auger_default_text, encoding="utf-8")
        expected_default = run("auger-default-a", auger_default)
        if (expected_default != run("auger-default-b", auger_default)
                or any(a == b for a, b in zip(expected_default, native_off))
                or any(a == b for a, b in zip(expected_default, expected))):
            raise oracle.OracleError("auger defaults (preserve_z=0) must repeat across JVMs and differ from baseline and custom")
        prefix = work / "solid-auger-default-rust"
        rust_capture(auger_default, prefix, check=True)
        if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != expected_default:
            raise oracle.OracleError("auger defaults: Rust solid raster or RGB differs from pinned Java")
        # Explicit OFF with auger + pre_blur in both attribute orders.
        for order_tag, snippet in (
            ("blur-first", 'yzCoefs="1 0 0 1 0 2.4" pre_blur="0.15" auger="0.236" auger_fx_priority="-1" auger_weight="0.75" auger_sym="0.35"'),
            ("auger-first", 'yzCoefs="1 0 0 1 0 2.4" auger="0.236" auger_fx_priority="-1" auger_weight="0.75" auger_sym="0.35" pre_blur="0.15"'),
        ):
            combo = work / f"solid-auger-{order_tag}.flame"
            combo.write_text(explicit_off_text.replace('yzCoefs="1 0 0 1 0 2.4"', snippet, 1), encoding="utf-8")
            exp_combo = run(f"auger-{order_tag}-a", combo)
            if exp_combo != run(f"auger-{order_tag}-b", combo):
                raise oracle.OracleError(f"auger {order_tag} did not repeat across JVMs")
            prefix = work / f"solid-auger-{order_tag}-rust"
            rust_capture(combo, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp_combo:
                raise oracle.OracleError(f"auger {order_tag}: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("priority", auger_text.replace('auger_fx_priority="-1"', 'auger_fx_priority="2"'),
             b"unsupported auger priority override"),
            ("neg-priority", auger_text.replace('auger_fx_priority="-1"', 'auger_fx_priority="-2"'),
             b"unsupported auger priority override"),
            ("single-quoted-priority", auger_text.replace('auger_fx_priority="-1"', "auger_fx_priority='-1'"),
             b"auger requires canonical double-quoted attributes"),
            ("spaced-priority", auger_text.replace('auger_fx_priority="-1"', 'auger_fx_priority= "-1"'),
             b"auger requires canonical double-quoted attributes"),
            ("entity-priority", auger_text.replace('auger_fx_priority="-1"', 'auger_fx_priority="&#45;1"'),
             b"auger requires canonical double-quoted attributes"),
            ("entity-param", auger_text.replace('auger_weight="0.75"', 'auger_weight="&#48;.75"'),
             b"auger requires canonical double-quoted attributes"),
            ("single-quoted-peer", auger_text.replace('auger="0.236" ', "auger=\"0.236\" name='fixture' "),
             b"auger requires canonical double-quoted attributes"),
            ("bad-shadow", auger_text.replace('sld_render_enabled="1"',
                                        'sld_render_enabled="1" sld_render_shadow_type="BOGUS"'),
             b"unsupported solid shadow type"),
            ("weighted", auger_text.replace('auger="0.236"',
                                            'wfield_type="IMAGE_MAP" auger="0.236"'),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('yzCoefs="1 0 0 1 0 2.4"',
                                             'yzCoefs="1 0 0 1 0 2.4" auger_freq="3.62"', 1),
             b"auger parameters require an auger variation"),
        ):
            source = work / f"solid-auger-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-auger-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"auger must reject unsupported {tag} before writing output")
        print("solid auger: Rust matches Java raster and RGB (preserve_z=1 custom + preserve_z=0 defaults); "
              "bad priority, bad shadow, weighting, and orphan rejected", flush=True)

    def _solid_sec_5():
        # Shadow-free solid spatial oversampling 1..=6 and MITCHELL primary kernel.
        def read_scaled_solid(prefix, label, oversample, expected_border):
            solid = prefix.with_suffix(".solid").read_bytes()
            rgb = prefix.with_suffix(".rgb").read_bytes()
            exp_w = WIDTH * oversample + 2 * expected_border
            exp_h = HEIGHT * oversample + 2 * expected_border
            if solid[:12] != struct.pack(">III", exp_w, exp_h, 2) or len(solid) != 12 + exp_w * exp_h * bindings.size:
                raise oracle.OracleError(f"{label}: unexpected solid raster dimensions or length")
            if len(rgb) != 3 * WIDTH * HEIGHT or not any(rgb):
                raise oracle.OracleError(f"{label}: invalid or blank solid RGB")
            flags = solid[12::bindings.size]
            if any(flag > 1 for flag in flags) or not any(flags):
                raise oracle.OracleError(f"{label}: invalid or empty solid occupancy")
            return solid, rgb

        def run_scaled_java(tag, source, oversample, expected_border):
            prefix = work / f"solid-{tag}"
            probe_pool.run([
                str(source), str(prefix), str(WIDTH), str(HEIGHT),
                str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid",
            ], slot="b" if tag.endswith("-b") else "a")
            return read_scaled_solid(prefix, tag, oversample, expected_border)

        def rust_release_capture(source, prefix, **kwargs):
            return _run_cmd([
                str(capture_bin), str(source), str(prefix),
                *map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS)), "--corpus",
            ], cwd=oracle.ROOT, timeout=120, **kwargs)

        os_captures = {}
        for tag, xml, os_val, border in (
            ("os3-mitchell",
             unscaled_text.replace('oversample="1" filter="1.0"',
                                   'oversample="3" filter="1.0" filter_kernel="MITCHELL"', 1)
             .replace('fg_opacity="1.2"', 'fg_opacity="1.0"', 1),
             3, 5),
            ("os3-mitchell-smooth",
             unscaled_text.replace('oversample="1" filter="1.0"',
                                   'oversample="3" filter="1.0" filter_kernel="MITCHELL_SMOOTH"', 1)
             .replace('fg_opacity="1.2"', 'fg_opacity="1.0"', 1),
             3, 5),
            ("os5-mitchell-explicit-off",
             explicit.read_text(encoding="utf-8").replace(
                 'oversample="1" filter="1.0"',
                 'oversample="5" filter="1.0" filter_kernel="MITCHELL"', 1),
             5, 8),
            ("os6-gaussian",
             unscaled_text.replace('oversample="1" filter="1.0"',
                                   'oversample="6" filter="0.5" filter_kernel="GAUSSIAN"', 1),
             6, 2),
        ):
            if xml in (unscaled_text, explicit.read_text(encoding="utf-8")):
                raise oracle.OracleError(f"missing oversample/MITCHELL fixture anchor for {tag}")
            src = work / f"solid-{tag}.flame"
            src.write_text(xml, encoding="utf-8")
            exp = run_scaled_java(f"{tag}-a", src, os_val, border)
            if exp != run_scaled_java(f"{tag}-b", src, os_val, border):
                raise oracle.OracleError(f"{tag}: Java did not repeat across JVMs")
            prefix = work / f"solid-{tag}-rust"
            rust_release_capture(src, prefix, check=True)
            if read_scaled_solid(prefix, f"{tag}-rust", os_val, border) != exp:
                raise oracle.OracleError(f"{tag}: Rust solid raster or RGB differs from pinned Java")
            os_captures[tag] = exp
        if os_captures["os3-mitchell"][0] != os_captures["os3-mitchell-smooth"][0]:
            raise oracle.OracleError("MITCHELL vs MITCHELL_SMOOTH at oversample=3 must share identical raster")
        if os_captures["os3-mitchell"][1] == os_captures["os3-mitchell-smooth"][1]:
            raise oracle.OracleError("MITCHELL vs MITCHELL_SMOOTH at oversample=3 must differ in RGB")
        if os_captures["os3-mitchell"][0] == os_captures["os5-mitchell-explicit-off"][0] or (
                os_captures["os3-mitchell"][1] == os_captures["os5-mitchell-explicit-off"][1]):
            raise oracle.OracleError("oversample=3 and oversample=5 must differ in raster and RGB")
        if os_captures["os3-mitchell"][1] == native_off[1] or os_captures["os6-gaussian"][1] == native_off[1]:
            raise oracle.OracleError("oversampled solid captures must differ from oversample=1 baseline")
        os5_replay_rgb = work / "solid-os5-mitchell-xml.rgb"
        subprocess.run([str(replay_bin), "--flame", str(work / "solid-os5-mitchell-explicit-off.flame"),
                        str(work / "solid-os5-mitchell-explicit-off-a.solid"), str(os5_replay_rgb)],
                       cwd=oracle.ROOT, check=True, timeout=120)
        if os5_replay_rgb.read_bytes() != os_captures["os5-mitchell-explicit-off"][1]:
            raise oracle.OracleError("oversample=5 MITCHELL XML replay differs from pinned Java RGB")
        bad_replay_flame = work / "solid-os5-mitchell-adaptive.flame"
        bad_replay_flame.write_text(
            (work / "solid-os5-mitchell-explicit-off.flame").read_text(encoding="utf-8").replace(
                'filter_kernel="MITCHELL"', 'filter_kernel="MITCHELL" filter_type="ADAPTIVE"', 1),
            encoding="utf-8",
        )
        bad_replay_out = work / "solid-os5-mitchell-adaptive.rgb"
        bad_replay = subprocess.run(
            [str(replay_bin), "--flame", str(bad_replay_flame),
             str(work / "solid-os5-mitchell-explicit-off-a.solid"), str(bad_replay_out)],
            cwd=oracle.ROOT, capture_output=True, timeout=120,
        )
        if bad_replay.returncode == 0 or b"unsupported solid filter type" not in bad_replay.stderr or bad_replay_out.exists():
            raise oracle.OracleError("XML replay must reject ADAPTIVE filter_type before writing output")
        ordinary_os4 = (oracle.ROOT / "fixtures/translation-only.flame").read_text(encoding="utf-8").replace(
            'oversample="3"', 'oversample="4"', 1)
        for tag, invalid, diagnostic in (
            ("fast-os7",
             text.replace('oversample="1"', 'oversample="7"', 1),
             b"oversample must be in 1..=6"),
            ("off-os7",
             unscaled_text.replace('oversample="1"', 'oversample="7"', 1),
             b"oversample must be in 1..=6"),
            ("off-os0",
             unscaled_text.replace('oversample="1"', 'oversample="0"', 1),
             b"oversample must be in 1..=6"),
            ("off-mitchell-zero",
             unscaled_text.replace('oversample="1" filter="1.0"',
                                   'oversample="3" filter="0.0" filter_kernel="MITCHELL"', 1),
             b"unsupported solid filter radius"),
            ("off-mitchell-adaptive",
             unscaled_text.replace('oversample="1" filter="1.0"',
                                   'oversample="3" filter="1.0" filter_kernel="MITCHELL" filter_type="ADAPTIVE"', 1),
             b"unsupported filter kernel, type or thresholds"),
            ("ordinary-os4",
             ordinary_os4,
             b"oversample must be in 1..=3"),
        ):
            source = work / f"solid-os-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-os-bad-{tag}-rust"
            refusal = rust_release_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"solid oversample/MITCHELL must reject unsupported {tag} before writing output")
        print("solid oversample/MITCHELL: Rust matches Java for os3/os5 MITCHELL, os3 MITCHELL_SMOOTH, os6 GAUSSIAN and "
              "XML replay; FAST os3/MITCHELL, os7, os0, zero radius, adaptive and ordinary os4 rejected", flush=True)

    def _solid_sec_6():
        # Zero-weight xform with zero-amount blur3D in shadow-free solids (runs warm-up step 0 and chaos transition).
        zw_xform = ('  <xform weight="0.0" color="0.68" symmetry="0.16" blur3D="0.0" blur3D_fx_priority="0" '
                    'coefs="1 0 0 1 0 0" post="0.5 0 0 0.5 0.02 0.03" chaos="{c0}" />\n')

        def zw_build(src, c0, *, trailing=False):
            # Two disjoint nonempty closed components with fixed peer chaos rows: {x1, x2} and {x3}.
            body = (src.replace('bubble="0.25" ', 'bubble="0.25" chaos="0 1 1 0" ', 1)
                       .replace('xerf="0.2" ', 'xerf="0.2" chaos="0 1 1 0" ', 1)
                       .replace('linear3D="1" ', 'linear3D="0.5" blur3D="0.35" chaos="0 0 0 1" ', 1))
            if trailing:
                body = (src.replace('bubble="0.25" ', 'bubble="0.25" chaos="1 1 0 0" ', 1)
                           .replace('xerf="0.2" ', 'xerf="0.2" chaos="1 1 0 0" ', 1)
                           .replace('linear3D="1" ', 'linear3D="0.5" blur3D="0.35" chaos="0 0 1 0" ', 1))
                return body.replace("  <palette ", zw_xform.format(c0=c0) + "  <palette ", 1)
            return body.replace("  <xform ", zw_xform.format(c0=c0) + "  <xform ", 1)

        zw_first_text = zw_build(unscaled_text, "1.0 1.0 1.0 0.0")
        zw_explicit_text = zw_build(explicit_off_text, "1.0 1.0 1.0 0.0")
        # Identical peer chaos rows; only index-0 chaos changes to steer into {x3}.
        zw_alt_text = zw_build(unscaled_text, "1.0 0.0 0.0 1.0")
        zw_trailing_text = zw_build(unscaled_text, "1.0 1.0 0.0 1.0", trailing=True)
        if (zw_first_text == unscaled_text or zw_explicit_text == explicit_off_text
                or zw_alt_text == zw_first_text or zw_trailing_text == unscaled_text):
            raise oracle.OracleError("missing synthetic zero-weight blur3D fixture anchor")
        zw_captures = {}
        for zw_tag, zw_xml in (
            ("zw-blur3d-first", zw_first_text),
            ("zw-blur3d-explicit-off", zw_explicit_text),
            ("zw-blur3d-alt", zw_alt_text),
            ("zw-blur3d-trailing", zw_trailing_text),
        ):
            src = work / f"solid-{zw_tag}.flame"
            src.write_text(zw_xml, encoding="utf-8")
            exp = run(f"{zw_tag}-a", src)
            if exp != run(f"{zw_tag}-b", src):
                raise oracle.OracleError(f"{zw_tag}: did not repeat across JVMs")
            prefix = work / f"solid-{zw_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{zw_tag}: Rust solid raster or RGB differs from pinned Java")
            zw_captures[zw_tag] = exp
        if zw_captures["zw-blur3d-first"] != zw_captures["zw-blur3d-explicit-off"]:
            raise oracle.OracleError("zero-weight blur3D omitted vs explicit OFF must match identically")
        if any(a == b for a, b in zip(zw_captures["zw-blur3d-first"], native_off)):
            raise oracle.OracleError("zero-weight blur3D steered orbit must differ from baseline in raster and RGB")
        if any(a == b for a, b in zip(zw_captures["zw-blur3d-first"], zw_captures["zw-blur3d-alt"])):
            raise oracle.OracleError("zero-weight blur3D index-0 chaos steering must isolate distinct targets in raster and RGB")
        all_zero_weights = re.sub(r'weight="[^"]*"', 'weight="0.0"', zw_first_text)
        for tag, invalid, diagnostic in (
            ("bad-shadow", zw_first_text.replace('sld_render_enabled="1"',
                                           'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("negative-weight", zw_first_text.replace('weight="0.0"', 'weight="-0.1"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("all-zero-weights", all_zero_weights,
             b"invalid total xform weight"),
            ("priority", zw_first_text.replace('blur3D_fx_priority="0"', 'blur3D_fx_priority="-2"', 1),
             b"unsupported blur3D priority override"),
            ("entity-amount", zw_first_text.replace('blur3D="0.0"', 'blur3D="&#48;.0"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted", zw_first_text.replace('blur3D="0.0"', "blur3D='0.0'", 1),
             b"invalid xform weight, color or variation amounts"),
            ("newline-tag", zw_first_text.replace('<xform weight="0.0"', '<xform\nweight="0.0"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("xmlns-decl", zw_first_text.replace('<xform weight="0.0"', "<xform xmlns:unused='urn:probe' weight=\"0.0\"", 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted-solid", zw_first_text.replace('sld_render_enabled="1"', "sld_render_enabled='1'", 1),
             b"invalid xform weight, color or variation amounts"),
            ("xml-comment", zw_first_text.replace('</flame>', '<!-- <xform weight="1" linear3D="1"/> --></flame>', 1),
             b"invalid xform weight, color or variation amounts"),
            ("double-space-chaos", zw_first_text.replace('chaos="1.0 1.0 1.0 0.0"', 'chaos="1.0  1.0 1.0 0.0"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("null-transition", zw_first_text.replace('chaos="1.0 1.0 1.0 0.0"', 'chaos="1.0 0.0 0.0 0.0"', 1),
             b"null solid transition"),
        ):
            source = work / f"solid-zw-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-zw-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"zero-weight blur3D must reject unsupported {tag} before writing output")
        print("solid zero-weight blur3D: Rust matches Java for index-0, explicit OFF, isolated chaos steering, and trailing placement; "
              "FAST, positive/negative/all-zero weights, linear3D=0, extra staged, priority, weighted, non-canonical spellings, null transition and final rejected", flush=True)

    def _solid_sec_7():
        # Post point symmetry (post_point_symmetry_wf, native post priority 1) in shadow-free solids.
        pps_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'post_point_symmetry_wf="1.0" post_point_symmetry_wf_fx_priority="1" '
            'post_point_symmetry_wf_centre_x="0.35" post_point_symmetry_wf_centre_y="-0.25" '
            'post_point_symmetry_wf_order="4" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        pps_final_explicit_off = explicit_off_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'post_point_symmetry_wf="1.0" post_point_symmetry_wf_fx_priority="1" '
            'post_point_symmetry_wf_centre_x="0.35" post_point_symmetry_wf_centre_y="-0.25" '
            'post_point_symmetry_wf_order="4" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        pps_ordinary_color_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" post_point_symmetry_wf="0.85" post_point_symmetry_wf_colorshift="0.27"',
            1,
        )
        pps_zero_amount_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" post_point_symmetry_wf="0"',
            1,
        )
        pps_neg_amount_text = pps_final_text.replace(
            'post_point_symmetry_wf="1.0"',
            'post_point_symmetry_wf="-0.85"',
            1,
        )
        pps_final_diffuse_zero_text = pps_final_text.replace(
            '<finalxform weight="0.0"',
            '<finalxform color_type="DIFFUSION" weight="0.0"',
            1,
        )
        pps_final_diffuse_pos_text = pps_final_diffuse_zero_text.replace(
            'post_point_symmetry_wf_order="4"',
            'post_point_symmetry_wf_order="4" post_point_symmetry_wf_colorshift="0.31"',
            1,
        )
        pps_final_diffuse_neg_text = pps_final_diffuse_zero_text.replace(
            'post_point_symmetry_wf_order="4"',
            'post_point_symmetry_wf_order="4" post_point_symmetry_wf_colorshift="-0.27"',
            1,
        )
        pps_clamped_order_text = pps_final_text.replace(
            'post_point_symmetry_wf_order="4"',
            'post_point_symmetry_wf_order="-3"',
            1,
        )
        pps_order_cap_text = pps_final_text.replace(
            'post_point_symmetry_wf_order="4"',
            'post_point_symmetry_wf_order="1023.5"',
            1,
        )
        pps_post_order_ab_text = pps_final_text.replace(
            'post_point_symmetry_wf="1.0"',
            'post_point_symmetry_wf="1.0" post_spherical="0.35"',
            1,
        )
        pps_post_order_ba_text = pps_final_text.replace(
            'post_point_symmetry_wf="1.0"',
            'post_spherical="0.35" post_point_symmetry_wf="1.0"',
            1,
        )
        if (pps_final_text == unscaled_text or pps_final_explicit_off == explicit_off_text
                or pps_ordinary_color_text == unscaled_text
                or pps_zero_amount_text == unscaled_text
                or pps_neg_amount_text == pps_final_text
                or pps_final_diffuse_zero_text == pps_final_text
                or pps_final_diffuse_pos_text == pps_final_diffuse_zero_text
                or pps_final_diffuse_neg_text == pps_final_diffuse_zero_text
                or pps_clamped_order_text == pps_final_text
                or pps_order_cap_text == pps_final_text
                or pps_post_order_ab_text == pps_final_text
                or pps_post_order_ba_text == pps_final_text):
            raise oracle.OracleError("missing synthetic post_point_symmetry_wf fixture anchor")
        pps_captures = {}
        for pps_tag, pps_xml in (
            ("pps-final", pps_final_text),
            ("pps-final-explicit-off", pps_final_explicit_off),
            ("pps-ordinary-color", pps_ordinary_color_text),
            ("pps-zero-amount", pps_zero_amount_text),
            ("pps-neg-amount", pps_neg_amount_text),
            ("pps-final-diffuse-zero", pps_final_diffuse_zero_text),
            ("pps-final-diffuse-pos", pps_final_diffuse_pos_text),
            ("pps-final-diffuse-neg", pps_final_diffuse_neg_text),
            ("pps-clamped-order", pps_clamped_order_text),
            ("pps-order-cap", pps_order_cap_text),
            ("pps-post-order-ab", pps_post_order_ab_text),
            ("pps-post-order-ba", pps_post_order_ba_text),
        ):
            src = work / f"solid-{pps_tag}.flame"
            src.write_text(pps_xml, encoding="utf-8")
            exp = run(f"{pps_tag}-a", src)
            if exp != run(f"{pps_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{pps_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{pps_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{pps_tag}: Rust solid raster or RGB differs from pinned Java")
            pps_captures[pps_tag] = exp
        if pps_captures["pps-final"] != pps_captures["pps-final-explicit-off"]:
            raise oracle.OracleError("post_point_symmetry_wf omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("pps-final-diffuse-zero", "pps-final-diffuse-pos", "positive colorshift on DIFFUSION final"),
            ("pps-final-diffuse-zero", "pps-final-diffuse-neg", "negative colorshift on DIFFUSION final"),
            ("pps-final-diffuse-pos", "pps-final-diffuse-neg", "positive vs negative colorshift on DIFFUSION final"),
            ("pps-final", "pps-clamped-order", "clamped order=1 vs order=4"),
            ("pps-final", "pps-neg-amount", "negative vs positive amount"),
            ("pps-post-order-ab", "pps-post-order-ba", "post variation ordering with post_spherical"),
        ):
            if any(a == b for a, b in zip(pps_captures[left], pps_captures[right])):
                raise oracle.OracleError(f"post_point_symmetry_wf {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("priority-zero", pps_final_text.replace('post_point_symmetry_wf_fx_priority="1"',
                                                     'post_point_symmetry_wf_fx_priority="0"', 1),
             b"unsupported post_point_symmetry_wf priority override"),
            ("priority-pre", pps_final_text.replace('post_point_symmetry_wf_fx_priority="1"',
                                                    'post_point_symmetry_wf_fx_priority="-1"', 1),
             b"unsupported post_point_symmetry_wf priority override"),
            ("bad-shadow", pps_final_text.replace('sld_render_enabled="1"',
                                            'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", pps_ordinary_color_text.replace('post_point_symmetry_wf="0.85"',
                                                         'wfield_type="IMAGE_MAP" post_point_symmetry_wf="0.85"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" post_point_symmetry_wf_order="4"', 1),
             b"post_point_symmetry_wf parameters require a post_point_symmetry_wf variation"),
            ("order-over-cap", pps_final_text.replace('post_point_symmetry_wf_order="4"',
                                                      'post_point_symmetry_wf_order="1025"', 1),
             b"unsupported post_point_symmetry_wf order"),
            ("order-frac-over-cap", pps_final_text.replace('post_point_symmetry_wf_order="4"',
                                                           'post_point_symmetry_wf_order="1024.5"', 1),
             b"unsupported post_point_symmetry_wf order"),
            ("single-quoted", pps_final_text.replace('post_point_symmetry_wf="1.0"',
                                                     "post_point_symmetry_wf='1.0'", 1),
             b"post_point_symmetry_wf requires canonical double-quoted attributes"),
            ("entity-order", pps_final_text.replace('post_point_symmetry_wf_order="4"',
                                                    'post_point_symmetry_wf_order="&#52;"', 1),
             b"post_point_symmetry_wf requires canonical double-quoted attributes"),
            ("newline-tag", pps_final_text.replace('<finalxform ', '<finalxform\n', 1),
             b"post_point_symmetry_wf requires canonical double-quoted attributes"),
            ("xmlns-decl", pps_final_text.replace('<finalxform ', "<finalxform xmlns:unused='urn:probe' ", 1),
             b"post_point_symmetry_wf requires canonical double-quoted attributes"),
            ("single-quoted-solid", pps_final_text.replace('sld_render_enabled="1"',
                                                           "sld_render_enabled='1'", 1),
             b"post_point_symmetry_wf requires canonical double-quoted attributes"),
            ("xml-comment", pps_final_text.replace('</flame>', '<!-- <finalxform weight="0.0" linear3D="1"/> --></flame>', 1),
             b"post_point_symmetry_wf requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-pps-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-pps-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"post_point_symmetry_wf must reject unsupported {tag} before writing output")
        print("solid post_point_symmetry_wf: Rust matches Java across 12 positive controls "
              "(final, explicit OFF, ordinary, zero/negative amount, isolated +/- DIFFUSION colorshift, "
              "clamped/1023.5 order, post_spherical ordering); 14 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_8():
        # Extrude (native ordinary priority 0, Z-overwrite with 2- or 4-draw RNG branch) in shadow-free solids.
        ext_pos_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" extrude="0.504" extrude_fx_priority="0"',
            1,
        )
        ext_pos_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="1" extrude="0.504" extrude_fx_priority="0"',
            1,
        )
        ext_neg_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" extrude="-0.45" extrude_root_face="0.5"',
            1,
        )
        ext_rf_zero_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" extrude="0.504" extrude_root_face="0.0"',
            1,
        )
        ext_rf_full_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" extrude="0.504" extrude_root_face="1.01"',
            1,
        )
        ext_before_linear_text = unscaled_text.replace(
            'linear3D="1"',
            'extrude="0.504" extrude_fx_priority="0" linear3D="1"',
            1,
        )
        ext_preserve_z_text = ext_pos_text.replace(
            'preserve_z="1"',
            'preserve_z="0"',
            1,
        )
        ext_zero_amount_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" extrude="0"',
            1,
        )
        ext_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'extrude="0.504" extrude_fx_priority="0" extrude_root_face="0.35" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        ext_ordinary_solo_text = unscaled_text.replace(
            'linear3D="1"',
            'extrude="0.504" extrude_fx_priority="0" extrude_root_face="0.35"',
            1,
        )
        ext_xmlns_name_text = ext_pos_text.replace(
            '<xform ',
            '<xform name="xmlns ornament" ',
            1,
        )
        if (ext_pos_text == unscaled_text or ext_pos_explicit_off == explicit_off_text
                or ext_neg_text == unscaled_text or ext_rf_zero_text == unscaled_text
                or ext_rf_full_text == unscaled_text or ext_before_linear_text == unscaled_text
                or ext_preserve_z_text == ext_pos_text or ext_zero_amount_text == unscaled_text
                or ext_final_text == unscaled_text or ext_ordinary_solo_text == unscaled_text
                or ext_xmlns_name_text == ext_pos_text):
            raise oracle.OracleError("missing synthetic extrude fixture anchor")
        ext_captures = {}
        for ext_tag, ext_xml in (
            ("ext-pos", ext_pos_text),
            ("ext-pos-explicit-off", ext_pos_explicit_off),
            ("ext-neg", ext_neg_text),
            ("ext-rf-zero", ext_rf_zero_text),
            ("ext-rf-full", ext_rf_full_text),
            ("ext-before-linear", ext_before_linear_text),
            ("ext-preserve-z", ext_preserve_z_text),
            ("ext-zero-amount", ext_zero_amount_text),
            ("ext-final", ext_final_text),
            ("ext-ordinary-solo", ext_ordinary_solo_text),
            ("ext-xmlns-name", ext_xmlns_name_text),
        ):
            src = work / f"solid-{ext_tag}.flame"
            src.write_text(ext_xml, encoding="utf-8")
            exp = run(f"{ext_tag}-a", src)
            if exp != run(f"{ext_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{ext_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{ext_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{ext_tag}: Rust solid raster or RGB differs from pinned Java")
            ext_captures[ext_tag] = exp
        if ext_captures["ext-pos"] != ext_captures["ext-pos-explicit-off"]:
            raise oracle.OracleError("extrude omitted vs explicit OFF must match identically")
        if ext_captures["ext-pos"] != ext_captures["ext-xmlns-name"]:
            raise oracle.OracleError("extrude xform name containing 'xmlns' word must match baseline extrude")
        for left, right, reason in (
            ("ext-pos", "ext-neg", "negative vs positive amount"),
            ("ext-pos", "ext-rf-zero", "root_face=0.0 vs default 0.5"),
            ("ext-pos", "ext-rf-full", "root_face=1.01 vs default 0.5"),
            ("ext-rf-zero", "ext-rf-full", "root_face=0.0 vs 1.01"),
            ("ext-pos", "ext-before-linear", "attribute ordering (z overwrite vs subsequent linear3D z add)"),
            ("ext-pos", "ext-zero-amount", "amount=0 vs amount=0.504"),
            ("ext-pos", "ext-ordinary-solo", "standalone ordinary extrude vs linear3D+extrude"),
        ):
            if any(a == b for a, b in zip(ext_captures[left], ext_captures[right])):
                raise oracle.OracleError(f"extrude {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("priority-pre", ext_pos_text.replace('extrude_fx_priority="0"', 'extrude_fx_priority="-2"', 1),
             b"unsupported extrude priority override"),
            ("priority-post", ext_pos_text.replace('extrude_fx_priority="0"', 'extrude_fx_priority="2"', 1),
             b"unsupported extrude priority override"),
            ("bad-shadow", ext_pos_text.replace('sld_render_enabled="1"',
                                          'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", ext_pos_text.replace('extrude="0.504"', 'wfield_type="IMAGE_MAP" extrude="0.504"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" extrude_root_face="0.5"', 1),
             b"extrude parameters require an extrude variation"),
            ("non-finite", ext_neg_text.replace('extrude_root_face="0.5"', 'extrude_root_face="NaN"', 1),
             b"invalid extrude_root_face"),
            ("neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted", ext_pos_text.replace('extrude="0.504"', "extrude='0.504'", 1),
             b"extrude requires canonical double-quoted attributes"),
            ("entity-root-face", ext_neg_text.replace('extrude_root_face="0.5"', 'extrude_root_face="&#48;.5"', 1),
             b"extrude requires canonical double-quoted attributes"),
            ("newline-tag", ext_pos_text.replace('<xform ', '<xform\n', 1),
             b"extrude requires canonical double-quoted attributes"),
            ("xmlns-decl", ext_pos_text.replace('<xform ', "<xform xmlns:unused='urn:probe' ", 1),
             b"extrude requires canonical double-quoted attributes"),
            ("reserved-xmlns-xml", ext_pos_text.replace('<xform ', '<xform xmlns:xml="http://www.w3.org/XML/1998/namespace" ', 1),
             b"extrude requires canonical double-quoted attributes"),
            ("gt-in-attr", ext_pos_text.replace('<xform ', '<xform name="a>b" ', 1),
             b"extrude requires canonical double-quoted attributes"),
            ("closing-xform", ext_pos_text[::-1].replace("/>"[::-1], "></xform>"[::-1], 1)[::-1],
             b"extrude requires canonical double-quoted attributes"),
            ("closing-flame-space", ext_pos_text.replace("</flame>", "</flame >", 1),
             b"extrude requires canonical double-quoted attributes"),
            ("prolog-pi", '<?jwf <jwf-flame ?>\n' + ext_pos_text,
             b"extrude requires canonical double-quoted attributes"),
            ("palette-tab", ext_pos_text.replace("<palette ", "<palette\t", 1),
             b"extrude requires canonical double-quoted attributes"),
            ("palette-cdata", re.sub(r'(<palette [^>]*>)(.*?)(</palette>)', r'\1<![CDATA[\2]]>\3', ext_pos_text, count=1, flags=re.S),
             b"extrude requires canonical double-quoted attributes"),
            ("double-space-coefs", re.sub(r'coefs="(\S+) ', r'coefs="\1  ', ext_pos_text, count=1),
             b"extrude requires canonical double-quoted attributes"),
            ("double-space-chaos", ext_pos_text.replace('extrude="0.504"', 'extrude="0.504" chaos="1  1 1"', 1),
             b"extrude requires canonical double-quoted attributes"),
            ("single-quoted-solid", ext_pos_text.replace('sld_render_enabled="1"', "sld_render_enabled='1'", 1),
             b"extrude requires canonical double-quoted attributes"),
            ("xml-comment", ext_pos_text.replace('</flame>', '<!-- <xform weight="1" linear3D="1"/> --></flame>', 1),
             b"extrude requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-ext-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-ext-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"extrude must reject unsupported {tag} before writing output")
        print("solid extrude: Rust matches Java across 11 positive controls "
              "(pos, explicit OFF, neg, root_face 0/1.01, attribute order, preserve_z, amount=0, final, solo xform, xmlns name); "
              "23 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_9():
        # flower_db (native ordinary priority 0, 3D petal/stem variation) in shadow-free solids.
        fdb_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" flower_db="0.26" flower_db_fx_priority="0"',
            1,
        )
        fdb_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="1" flower_db="0.26" flower_db_fx_priority="0"',
            1,
        )
        fdb_corpus_params = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" flower_db="0.26" flower_db_fx_priority="0" '
            'flower_db_petals="6.0" flower_db_petal_split="2.3" flower_db_petal_spread="-6.04" '
            'flower_db_stem_thickness="1.0" flower_db_stem_length="4.98" '
            'flower_db_petal_fold_strength="0.0" flower_db_petal_fold_radius="1.0"',
            1,
        )
        fdb_fold_text = fdb_corpus_params.replace(
            'flower_db_petal_fold_strength="0.0" flower_db_petal_fold_radius="1.0"',
            'flower_db_petal_fold_strength="0.75" flower_db_petal_fold_radius="0.2"',
            1,
        )
        fdb_before_linear = unscaled_text.replace(
            'linear3D="1"',
            'flower_db="0.26" flower_db_fx_priority="0" flower_db_petal_fold_strength="0.75" '
            'flower_db_petal_fold_radius="0.2" linear3D="1"',
            1,
        )
        fdb_after_linear = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" flower_db="0.26" flower_db_fx_priority="0" flower_db_petal_fold_strength="0.75" '
            'flower_db_petal_fold_radius="0.2"',
            1,
        )
        fdb_preserve_z_off = fdb_default_text.replace(
            'preserve_z="1"',
            'preserve_z="0"',
            1,
        )
        fdb_neg_amount = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" flower_db="-0.26" flower_db_fx_priority="0"',
            1,
        )
        fdb_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'flower_db="0.26" flower_db_fx_priority="0" flower_db_stem_length="2.5" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        fdb_solo_text = unscaled_text.replace(
            'linear3D="1"',
            'flower_db="0.26" flower_db_fx_priority="0" flower_db_stem_length="4.0"',
            1,
        )
        if (fdb_default_text == unscaled_text or fdb_explicit_off == explicit_off_text
                or fdb_corpus_params == unscaled_text or fdb_fold_text == fdb_corpus_params
                or fdb_before_linear == unscaled_text or fdb_after_linear == unscaled_text
                or fdb_preserve_z_off == fdb_default_text or fdb_neg_amount == unscaled_text
                or fdb_final_text == unscaled_text or fdb_solo_text == unscaled_text):
            raise oracle.OracleError("missing synthetic flower_db fixture anchor")
        fdb_captures = {}
        for fdb_tag, fdb_xml in (
            ("fdb-default", fdb_default_text),
            ("fdb-explicit-off", fdb_explicit_off),
            ("fdb-corpus-params", fdb_corpus_params),
            ("fdb-fold", fdb_fold_text),
            ("fdb-before-linear", fdb_before_linear),
            ("fdb-after-linear", fdb_after_linear),
            ("fdb-preserve-z-off", fdb_preserve_z_off),
            ("fdb-neg-amount", fdb_neg_amount),
            ("fdb-final", fdb_final_text),
            ("fdb-solo", fdb_solo_text),
        ):
            src = work / f"solid-{fdb_tag}.flame"
            src.write_text(fdb_xml, encoding="utf-8")
            exp = run(f"{fdb_tag}-a", src)
            if exp != run(f"{fdb_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{fdb_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{fdb_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{fdb_tag}: Rust solid raster or RGB differs from pinned Java")
            fdb_captures[fdb_tag] = exp
        if fdb_captures["fdb-default"] != fdb_captures["fdb-explicit-off"]:
            raise oracle.OracleError("flower_db omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("fdb-default", "fdb-corpus-params", "corpus params vs defaults"),
            ("fdb-corpus-params", "fdb-fold", "nonzero petal_fold_strength vs 0"),
            ("fdb-before-linear", "fdb-after-linear", "attribute ordering (rnew on accumulated pVarTP)"),
            ("fdb-default", "fdb-neg-amount", "negative vs positive amount"),
            ("fdb-default", "fdb-solo", "standalone flower_db vs linear3D+flower_db"),
        ):
            if any(a == b for a, b in zip(fdb_captures[left], fdb_captures[right])):
                raise oracle.OracleError(f"flower_db {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("priority-pre", fdb_default_text.replace('flower_db_fx_priority="0"', 'flower_db_fx_priority="-2"', 1),
             b"unsupported flower_db priority override"),
            ("priority-post", fdb_default_text.replace('flower_db_fx_priority="0"', 'flower_db_fx_priority="2"', 1),
             b"unsupported flower_db priority override"),
            ("bad-shadow", fdb_default_text.replace('sld_render_enabled="1"',
                                              'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", fdb_default_text.replace('flower_db="0.26"', 'wfield_type="IMAGE_MAP" flower_db="0.26"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan-petals", unscaled_text.replace('linear3D="1"', 'linear3D="1" flower_db_petals="6.0"', 1),
             b"flower_db parameters require a flower_db variation"),
            ("orphan-fold", unscaled_text.replace('linear3D="1"', 'linear3D="1" flower_db_petal_fold_radius="1.0"', 1),
             b"flower_db parameters require a flower_db variation"),
            ("non-finite", fdb_corpus_params.replace('flower_db_stem_length="4.98"', 'flower_db_stem_length="NaN"', 1),
             b"invalid flower_db_stem_length"),
            ("neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted", fdb_default_text.replace('flower_db="0.26"', "flower_db='0.26'", 1),
             b"flower_db requires canonical double-quoted attributes"),
            ("xml-comment", fdb_default_text.replace('</flame>', '<!-- note --></flame>', 1),
             b"flower_db requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-fdb-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-fdb-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"flower_db must reject unsupported {tag} before writing output")
        print("solid flower_db: Rust matches Java across 10 positive controls "
              "(default, explicit OFF, corpus params, fold, attribute order, preserve_z, neg amount, final, solo); "
              "11 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_10():
        # glynnSim2 (native ordinary priority 0, 2D + preserve_z with 1- or 2-draw RNG branch) in shadow-free solids.
        gs2_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" glynnSim2="0.75" glynnSim2_fx_priority="0"',
            1,
        )
        gs2_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="1" glynnSim2="0.75" glynnSim2_fx_priority="0"',
            1,
        )
        gs2_corpus_params = unscaled_text.replace(
            'linear3D="1"',
            'glynnSim2="1.0" glynnSim2_fx_priority="0" glynnSim2_radius="1.0" glynnSim2_thickness="0.1" '
            'glynnSim2_contrast="0.5" glynnSim2_pow="1.5" glynnSim2_phi1="86.28" glynnSim2_phi2="150.0" '
            'extrude="-0.4724" extrude_fx_priority="0" extrude_root_face="0.5"',
            1,
        )
        gs2_neg_pow = gs2_default_text.replace(
            'glynnSim2="0.75"',
            'glynnSim2="0.75" glynnSim2_pow="-1.5"',
            1,
        )
        gs2_neg_radius_even_pow = gs2_default_text.replace(
            'glynnSim2="0.75"',
            'glynnSim2="0.75" glynnSim2_radius="-0.75" glynnSim2_pow="2.0"',
            1,
        )
        gs2_clamped = gs2_default_text.replace(
            'glynnSim2="0.75"',
            'glynnSim2="0.75" glynnSim2_thickness="2.5" glynnSim2_contrast="-0.5"',
            1,
        )
        gs2_contrast_one = gs2_default_text.replace(
            'glynnSim2="0.75"',
            'glynnSim2="0.75" glynnSim2_contrast="1.0" glynnSim2_radius="0.45"',
            1,
        )
        gs2_preserve_z_off = gs2_default_text.replace(
            'preserve_z="1"',
            'preserve_z="0"',
            1,
        )
        gs2_neg_amount = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" glynnSim2="-0.75" glynnSim2_fx_priority="0"',
            1,
        )
        gs2_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'glynnSim2="0.5" glynnSim2_fx_priority="0" glynnSim2_radius="0.8" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        gs2_solo_text = unscaled_text.replace(
            'linear3D="1"',
            'glynnSim2="0.75" glynnSim2_fx_priority="0" glynnSim2_radius="0.75"',
            1,
        )
        if (gs2_default_text == unscaled_text or gs2_explicit_off == explicit_off_text
                or gs2_corpus_params == unscaled_text or gs2_neg_pow == gs2_default_text
                or gs2_neg_radius_even_pow == gs2_default_text
                or gs2_clamped == gs2_default_text or gs2_contrast_one == gs2_default_text
                or gs2_preserve_z_off == gs2_default_text or gs2_neg_amount == unscaled_text
                or gs2_final_text == unscaled_text or gs2_solo_text == unscaled_text):
            raise oracle.OracleError("missing synthetic glynnSim2 fixture anchor")
        gs2_captures = {}
        for gs2_tag, gs2_xml in (
            ("gs2-default", gs2_default_text),
            ("gs2-explicit-off", gs2_explicit_off),
            ("gs2-corpus-params", gs2_corpus_params),
            ("gs2-neg-pow", gs2_neg_pow),
            ("gs2-neg-radius-even-pow", gs2_neg_radius_even_pow),
            ("gs2-clamped", gs2_clamped),
            ("gs2-contrast-one", gs2_contrast_one),
            ("gs2-preserve-z-off", gs2_preserve_z_off),
            ("gs2-neg-amount", gs2_neg_amount),
            ("gs2-final", gs2_final_text),
            ("gs2-solo", gs2_solo_text),
        ):
            src = work / f"solid-{gs2_tag}.flame"
            src.write_text(gs2_xml, encoding="utf-8")
            exp = run(f"{gs2_tag}-a", src)
            if exp != run(f"{gs2_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{gs2_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{gs2_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{gs2_tag}: Rust solid raster or RGB differs from pinned Java")
            gs2_captures[gs2_tag] = exp
        if gs2_captures["gs2-default"] != gs2_captures["gs2-explicit-off"]:
            raise oracle.OracleError("glynnSim2 omitted vs explicit OFF must match identically")
        if gs2_captures["gs2-default"] != gs2_captures["gs2-neg-pow"]:
            raise oracle.OracleError("glynnSim2 pow=-1.5 must match pow=1.5 via abs(pow)")
        for left, right, reason in (
            ("gs2-default", "gs2-corpus-params", "corpus glynnSim2+extrude vs default"),
            ("gs2-default", "gs2-clamped", "clamped thickness/contrast vs defaults"),
            ("gs2-default", "gs2-contrast-one", "contrast=1 radius=0.45 vs defaults"),
            ("gs2-default", "gs2-preserve-z-off", "preserve_z=0 vs preserve_z=1"),
            ("gs2-default", "gs2-neg-amount", "negative vs positive amount"),
            ("gs2-default", "gs2-solo", "standalone glynnSim2 vs linear3D+glynnSim2"),
        ):
            if any(a == b for a, b in zip(gs2_captures[left], gs2_captures[right])):
                raise oracle.OracleError(f"glynnSim2 {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("priority-pre", gs2_default_text.replace('glynnSim2_fx_priority="0"', 'glynnSim2_fx_priority="-2"', 1),
             b"unsupported glynnSim2 priority override"),
            ("priority-post", gs2_default_text.replace('glynnSim2_fx_priority="0"', 'glynnSim2_fx_priority="2"', 1),
             b"unsupported glynnSim2 priority override"),
            ("bad-shadow", gs2_default_text.replace('sld_render_enabled="1"',
                                              'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", gs2_default_text.replace('glynnSim2="0.75"', 'wfield_type="IMAGE_MAP" glynnSim2="0.75"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" glynnSim2_radius="1.0"', 1),
             b"glynnSim2 parameters require a glynnSim2 variation"),
            ("alt-name", gs2_default_text.replace('glynnSim2="0.75"', 'glynnSim2="0.75" GlynnSim2_radius="1.0"', 1),
             b"unsupported xform attribute: GlynnSim2_radius"),
            ("non-finite", gs2_default_text.replace('glynnSim2="0.75"', 'glynnSim2="0.75" glynnSim2_phi1="NaN"', 1),
             b"invalid glynnSim2_phi1"),
            ("neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted", gs2_default_text.replace('glynnSim2="0.75"', "glynnSim2='0.75'", 1),
             b"glynnSim2 requires canonical double-quoted attributes"),
            ("xml-comment", gs2_default_text.replace('</flame>', '<!-- note --></flame>', 1),
             b"glynnSim2 requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-gs2-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-gs2-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"glynnSim2 must reject unsupported {tag} before writing output")
        print("solid glynnSim2: Rust matches Java across 11 positive controls "
              "(default, explicit OFF, corpus+extrude, neg pow, neg radius+pow=2, clamped thickness/contrast, contrast=1, preserve_z, neg amount, final, solo); "
              "11 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_11():
        # lazyjess (native ordinary priority 0, 2D polygon/strip fold + preserve_z) in shadow-free solids.
        lj_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" lazyjess="0.55" lazyjess_fx_priority="0"',
            1,
        )
        lj_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.35" lazyjess="0.55" lazyjess_fx_priority="0"',
            1,
        )
        lj_corpus_n2 = unscaled_text.replace(
            'linear3D="1"',
            'lazyjess="0.8956" lazyjess_fx_priority="0" lazyjess_n="2" '
            'lazyjess_spin="3.141592653589793" lazyjess_space="0.0" lazyjess_corner="3" '
            'extrude="-0.05" extrude_fx_priority="0" extrude_root_face="0.5"',
            1,
        )
        lj_n2_spin_corner = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" lazyjess="0.55" lazyjess_fx_priority="0" lazyjess_n="2" '
            'lazyjess_spin="1.2" lazyjess_space="0.35" lazyjess_corner="3"',
            1,
        )
        lj_n_clamped = lj_n2_spin_corner.replace('lazyjess_n="2"', 'lazyjess_n="-3"', 1)
        lj_n5_poly = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" lazyjess="0.55" lazyjess_fx_priority="0" lazyjess_n="4.6" '
            'lazyjess_spin="-12.0" lazyjess_space="0.25" lazyjess_corner="1.6"',
            1,
        )
        lj_preserve_z_off = lj_default_text.replace('preserve_z="1"', 'preserve_z="0"', 1)
        lj_neg_amount = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" lazyjess="-0.8956" lazyjess_fx_priority="0"',
            1,
        )
        lj_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'lazyjess="0.6" lazyjess_fx_priority="0" lazyjess_n="3" lazyjess_spin="1.0" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        lj_solo_text = unscaled_text.replace(
            'linear3D="1"',
            'lazyjess="0.8956" lazyjess_fx_priority="0" lazyjess_n="4" lazyjess_spin="1.1"',
            1,
        )
        if (lj_default_text == unscaled_text or lj_explicit_off == explicit_off_text
                or lj_corpus_n2 == unscaled_text or lj_n2_spin_corner == unscaled_text
                or lj_n_clamped == lj_n2_spin_corner or lj_n5_poly == unscaled_text
                or lj_preserve_z_off == lj_default_text or lj_neg_amount == unscaled_text
                or lj_final_text == unscaled_text or lj_solo_text == unscaled_text):
            raise oracle.OracleError("missing synthetic lazyjess fixture anchor")
        lj_captures = {}
        for lj_tag, lj_xml in (
            ("lj-default", lj_default_text),
            ("lj-explicit-off", lj_explicit_off),
            ("lj-corpus-n2", lj_corpus_n2),
            ("lj-n2-spin-corner", lj_n2_spin_corner),
            ("lj-n-clamped", lj_n_clamped),
            ("lj-n5-poly", lj_n5_poly),
            ("lj-preserve-z-off", lj_preserve_z_off),
            ("lj-neg-amount", lj_neg_amount),
            ("lj-final", lj_final_text),
            ("lj-solo", lj_solo_text),
        ):
            src = work / f"solid-{lj_tag}.flame"
            src.write_text(lj_xml, encoding="utf-8")
            exp = run(f"{lj_tag}-a", src)
            if exp != run(f"{lj_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{lj_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{lj_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{lj_tag}: Rust solid raster or RGB differs from pinned Java")
            lj_captures[lj_tag] = exp
        if lj_captures["lj-default"] != lj_captures["lj-explicit-off"]:
            raise oracle.OracleError("lazyjess omitted vs explicit OFF must match identically")
        if lj_captures["lj-n2-spin-corner"] != lj_captures["lj-n-clamped"]:
            raise oracle.OracleError("lazyjess n < 2 must clamp to n = 2")
        for left, right, reason in (
            ("lj-default", "lj-corpus-n2", "corpus lazyjess n=2 + extrude vs default"),
            ("lj-default", "lj-n5-poly", "n=5 spin/space/corner vs defaults"),
            ("lj-default", "lj-preserve-z-off", "preserve_z=0 vs preserve_z=1"),
            ("lj-default", "lj-neg-amount", "negative vs positive amount"),
            ("lj-default", "lj-solo", "standalone lazyjess vs linear3D+lazyjess"),
        ):
            if any(a == b for a, b in zip(lj_captures[left], lj_captures[right])):
                raise oracle.OracleError(f"lazyjess {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("priority-pre", lj_default_text.replace('lazyjess_fx_priority="0"', 'lazyjess_fx_priority="-2"', 1),
             b"unsupported lazyjess priority override"),
            ("priority-post", lj_default_text.replace('lazyjess_fx_priority="0"', 'lazyjess_fx_priority="2"', 1),
             b"unsupported lazyjess priority override"),
            ("bad-shadow", lj_default_text.replace('sld_render_enabled="1"',
                                             'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", lj_default_text.replace('lazyjess="0.55"', 'wfield_type="IMAGE_MAP" lazyjess="0.55"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" lazyjess_n="2"', 1),
             b"lazyjess parameters require a lazyjess variation"),
            ("non-finite", lj_default_text.replace('lazyjess="0.55"', 'lazyjess="0.55" lazyjess_spin="NaN"', 1),
             b"invalid lazyjess_spin"),
            ("neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted", lj_default_text.replace('lazyjess="0.55"', "lazyjess='0.55'", 1),
             b"lazyjess requires canonical double-quoted attributes"),
            ("xml-comment", lj_default_text.replace('</flame>', '<!-- note --></flame>', 1),
             b"lazyjess requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-lj-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-lj-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"lazyjess must reject unsupported {tag} before writing output")
        print("solid lazyjess: Rust matches Java across 10 positive controls "
              "(default, explicit OFF, corpus n=2+extrude, n=2 spin/space/corner, n<2 clamp, n=4.6/corner=1.6/spin=-12 poly, preserve_z, neg amount, final, solo); "
              "10 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_12():
        # fract_julia_wf (native ordinary priority 0, escape-time Julia fractal) in shadow-free solids.
        fj_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" fract_julia_wf="0.5" fract_julia_wf_fx_priority="0"',
            1,
        )
        fj_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="1" fract_julia_wf="0.5" fract_julia_wf_fx_priority="0"',
            1,
        )
        fj_corpus_params = unscaled_text.replace(
            'linear3D="1"',
            'fract_julia_wf="1.0" fract_julia_wf_fx_priority="0" fract_julia_wf_max_iter="100" '
            'fract_julia_wf_xmin="-0.36" fract_julia_wf_xmax="2.0" fract_julia_wf_ymin="-2.0" fract_julia_wf_ymax="2.0" '
            'fract_julia_wf_buddhabrot_mode="0" fract_julia_wf_power="2" fract_julia_wf_xseed="0.57956625" '
            'fract_julia_wf_yseed="-0.34342143" fract_julia_wf_direct_color="1" fract_julia_wf_scalez="11.580063" '
            'fract_julia_wf_clip_iter_min="4" fract_julia_wf_clip_iter_max="-5" fract_julia_wf_max_clip_iter="4" '
            'fract_julia_wf_buddhabrot_min_iter="7" fract_julia_wf_scale="2.0" fract_julia_wf_offsetx="0.0" '
            'fract_julia_wf_offsety="0.0" fract_julia_wf_offsetz="0.0" fract_julia_wf_z_fill="1.0" fract_julia_wf_z_logscale="0"',
            1,
        )
        fj_p3_z_fill = fj_default_text.replace(
            'fract_julia_wf="0.5"',
            'fract_julia_wf="0.5" fract_julia_wf_power="3" fract_julia_wf_z_fill="0.6"',
            1,
        )
        fj_power4 = fj_default_text.replace(
            'fract_julia_wf="0.5"',
            'fract_julia_wf="0.5" fract_julia_wf_power="4" fract_julia_wf_direct_color="0"',
            1,
        )
        fj_power5 = fj_default_text.replace(
            'fract_julia_wf="0.5"',
            'fract_julia_wf="0.5" fract_julia_wf_power="5" fract_julia_wf_xseed="0.2" fract_julia_wf_yseed="-0.15"',
            1,
        )
        fj_power6 = fj_default_text.replace(
            'fract_julia_wf="0.5"',
            'fract_julia_wf="0.5" fract_julia_wf_power="6" fract_julia_wf_xseed="0.2" fract_julia_wf_yseed="-0.15"',
            1,
        )
        fj_color_only = fj_default_text.replace(
            'fract_julia_wf="0.5"',
            'fract_julia_wf="0.5" fract_julia_wf_color_only="1" fract_julia_wf_clip_iter_min="0" fract_julia_wf_clip_iter_max="0"',
            1,
        )
        fj_z_logscale = fj_default_text.replace(
            'fract_julia_wf="0.5"',
            'fract_julia_wf="0.5" fract_julia_wf_z_logscale="1"',
            1,
        )
        fj_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'fract_julia_wf="0.4" fract_julia_wf_fx_priority="0" fract_julia_wf_z_fill="0.5" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (fj_default_text == unscaled_text or fj_explicit_off == explicit_off_text
                or fj_corpus_params == unscaled_text or fj_p3_z_fill == fj_default_text
                or fj_power4 == fj_default_text or fj_power5 == fj_default_text
                or fj_power6 == fj_default_text or fj_color_only == fj_default_text
                or fj_z_logscale == fj_default_text or fj_final_text == unscaled_text):
            raise oracle.OracleError("missing synthetic fract_julia_wf fixture anchor")
        fj_captures = {}
        for fj_tag, fj_xml in (
            ("fj-default", fj_default_text),
            ("fj-explicit-off", fj_explicit_off),
            ("fj-corpus-params", fj_corpus_params),
            ("fj-p3-z-fill", fj_p3_z_fill),
            ("fj-power4", fj_power4),
            ("fj-power5", fj_power5),
            ("fj-power6", fj_power6),
            ("fj-color-only", fj_color_only),
            ("fj-z-logscale", fj_z_logscale),
            ("fj-final", fj_final_text),
        ):
            src = work / f"solid-{fj_tag}.flame"
            src.write_text(fj_xml, encoding="utf-8")
            exp = run(f"{fj_tag}-a", src)
            if exp != run(f"{fj_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{fj_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{fj_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{fj_tag}: Rust solid raster or RGB differs from pinned Java")
            fj_captures[fj_tag] = exp
        if fj_captures["fj-default"] != fj_captures["fj-explicit-off"]:
            raise oracle.OracleError("fract_julia_wf omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("fj-default", "fj-corpus-params", "corpus params vs defaults"),
            ("fj-default", "fj-p3-z-fill", "power=3 + z_fill vs defaults"),
            ("fj-default", "fj-power4", "power=4 + direct_color=0 vs defaults"),
            ("fj-power5", "fj-power6", "power=5 vs power=6"),
            ("fj-default", "fj-color-only", "color_only=1 vs default"),
            ("fj-default", "fj-z-logscale", "z_logscale=1 vs z_logscale=0"),
        ):
            if any(a == b for a, b in zip(fj_captures[left], fj_captures[right])):
                raise oracle.OracleError(f"fract_julia_wf {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("priority-pre", fj_default_text.replace('fract_julia_wf_fx_priority="0"', 'fract_julia_wf_fx_priority="-2"', 1),
             b"unsupported fract_julia_wf priority override"),
            ("priority-post", fj_default_text.replace('fract_julia_wf_fx_priority="0"', 'fract_julia_wf_fx_priority="2"', 1),
             b"unsupported fract_julia_wf priority override"),
            ("bad-shadow", fj_default_text.replace('sld_render_enabled="1"',
                                             'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", fj_default_text.replace('fract_julia_wf="0.5"', 'wfield_type="IMAGE_MAP" fract_julia_wf="0.5"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" fract_julia_wf_power="3"', 1),
             b"fract_julia_wf parameters require a fract_julia_wf variation"),
            ("buddhabrot", fj_default_text.replace('fract_julia_wf="0.5"', 'fract_julia_wf="0.5" fract_julia_wf_buddhabrot_mode="1"', 1),
             b"unsupported fract_julia_wf buddhabrot_mode"),
            ("zero-iter", fj_default_text.replace('fract_julia_wf="0.5"', 'fract_julia_wf="0.5" fract_julia_wf_max_iter="0.49"', 1),
             b"unsupported fract_julia_wf max_iter"),
            ("huge-power", fj_default_text.replace('fract_julia_wf="0.5"', 'fract_julia_wf="0.5" fract_julia_wf_power="17"', 1),
             b"unsupported fract_julia_wf power"),
            ("huge-iter", fj_default_text.replace('fract_julia_wf="0.5"', 'fract_julia_wf="0.5" fract_julia_wf_max_iter="1001"', 1),
             b"unsupported fract_julia_wf max_iter"),
            ("huge-clip", fj_default_text.replace('fract_julia_wf="0.5"', 'fract_julia_wf="0.5" fract_julia_wf_max_clip_iter="65"', 1),
             b"unsupported fract_julia_wf max_clip_iter"),
            ("budget-cap", fj_default_text.replace('fract_julia_wf="0.5"', 'fract_julia_wf="0.5" fract_julia_wf_power="16" fract_julia_wf_max_iter="1000" fract_julia_wf_max_clip_iter="10"', 1),
             b"unsupported fract_julia_wf iteration budget"),
            ("non-finite", fj_default_text.replace('fract_julia_wf="0.5"', 'fract_julia_wf="0.5" fract_julia_wf_xseed="NaN"', 1),
             b"invalid fract_julia_wf_xseed"),
            ("neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted", fj_default_text.replace('fract_julia_wf="0.5"', "fract_julia_wf='0.5'", 1),
             b"fract_julia_wf requires canonical double-quoted attributes"),
            ("xml-comment", fj_default_text.replace('</flame>', '<!-- note --></flame>', 1),
             b"fract_julia_wf requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-fj-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-fj-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"fract_julia_wf must reject unsupported {tag} before writing output")
        print("solid fract_julia_wf: Rust matches Java across 10 positive controls "
              "(default, explicit OFF, corpus params, power=3+z_fill, power=4, power=5, power=6, color_only, z_logscale, final); "
              "16 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_13():
        # fract_dragon_wf (native ordinary priority 0, escape-time Dragon fractal with x87 log10 z_logscale) in shadow-free solids.
        fd_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" fract_dragon_wf="0.5" fract_dragon_wf_fx_priority="0"',
            1,
        )
        fd_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="1" fract_dragon_wf="0.5" fract_dragon_wf_fx_priority="0"',
            1,
        )
        fd_corpus_params = unscaled_text.replace(
            'linear3D="1"',
            'fract_dragon_wf="1.0" fract_dragon_wf_fx_priority="0" fract_dragon_wf_max_iter="131" '
            'fract_dragon_wf_xmin="-2.0" fract_dragon_wf_xmax="2.0" fract_dragon_wf_ymin="-1.6" fract_dragon_wf_ymax="4.14" '
            'fract_dragon_wf_buddhabrot_mode="0" fract_dragon_wf_xseed="0.31488556" fract_dragon_wf_yseed="1.3954215" '
            'fract_dragon_wf_direct_color="1" fract_dragon_wf_scalez="34.7428727" fract_dragon_wf_clip_iter_min="4" '
            'fract_dragon_wf_clip_iter_max="-5" fract_dragon_wf_max_clip_iter="3" fract_dragon_wf_buddhabrot_min_iter="7" '
            'fract_dragon_wf_scale="2.0" fract_dragon_wf_offsetx="-0.5" fract_dragon_wf_offsety="0.0" '
            'fract_dragon_wf_offsetz="0.0" fract_dragon_wf_z_fill="1.0" fract_dragon_wf_z_logscale="1"',
            1,
        )
        fd_logscale_off = fd_corpus_params.replace('fract_dragon_wf_z_logscale="1"', 'fract_dragon_wf_z_logscale="0"', 1)
        fd_z_fill_off = fd_corpus_params.replace('fract_dragon_wf_z_fill="1.0"', 'fract_dragon_wf_z_fill="0.0"', 1)
        fd_color_only = fd_default_text.replace(
            'fract_dragon_wf="0.5"',
            'fract_dragon_wf="0.5" fract_dragon_wf_color_only="1" fract_dragon_wf_clip_iter_min="0" fract_dragon_wf_clip_iter_max="0"',
            1,
        )
        fd_neg_amount = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" fract_dragon_wf="-0.5" fract_dragon_wf_fx_priority="0" fract_dragon_wf_z_logscale="1"',
            1,
        )
        fd_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'fract_dragon_wf="0.4" fract_dragon_wf_fx_priority="0" fract_dragon_wf_z_fill="0.5" '
            'fract_dragon_wf_z_logscale="1" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (fd_default_text == unscaled_text or fd_explicit_off == explicit_off_text
                or fd_corpus_params == unscaled_text or fd_logscale_off == fd_corpus_params
                or fd_z_fill_off == fd_corpus_params or fd_color_only == fd_default_text
                or fd_neg_amount == unscaled_text or fd_final_text == unscaled_text):
            raise oracle.OracleError("missing synthetic fract_dragon_wf fixture anchor")
        fd_captures = {}
        for fd_tag, fd_xml in (
            ("fd-default", fd_default_text),
            ("fd-explicit-off", fd_explicit_off),
            ("fd-corpus-params", fd_corpus_params),
            ("fd-logscale-off", fd_logscale_off),
            ("fd-z-fill-off", fd_z_fill_off),
            ("fd-color-only", fd_color_only),
            ("fd-neg-amount", fd_neg_amount),
            ("fd-final", fd_final_text),
        ):
            src = work / f"solid-{fd_tag}.flame"
            src.write_text(fd_xml, encoding="utf-8")
            exp = run(f"{fd_tag}-a", src)
            if exp != run(f"{fd_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{fd_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{fd_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{fd_tag}: Rust solid raster or RGB differs from pinned Java")
            fd_captures[fd_tag] = exp
        if fd_captures["fd-default"] != fd_captures["fd-explicit-off"]:
            raise oracle.OracleError("fract_dragon_wf omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("fd-default", "fd-corpus-params", "corpus params vs defaults"),
            ("fd-corpus-params", "fd-logscale-off", "z_logscale=1 vs z_logscale=0"),
            ("fd-corpus-params", "fd-z-fill-off", "z_fill=1 vs z_fill=0 under z_logscale=1"),
            ("fd-default", "fd-color-only", "color_only=1 vs default"),
            ("fd-default", "fd-neg-amount", "negative vs positive amount"),
        ):
            if any(a == b for a, b in zip(fd_captures[left], fd_captures[right])):
                raise oracle.OracleError(f"fract_dragon_wf {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("priority-pre", fd_default_text.replace('fract_dragon_wf_fx_priority="0"', 'fract_dragon_wf_fx_priority="-2"', 1),
             b"unsupported fract_dragon_wf priority override"),
            ("priority-post", fd_default_text.replace('fract_dragon_wf_fx_priority="0"', 'fract_dragon_wf_fx_priority="2"', 1),
             b"unsupported fract_dragon_wf priority override"),
            ("bad-shadow", fd_default_text.replace('sld_render_enabled="1"',
                                             'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", fd_default_text.replace('fract_dragon_wf="0.5"', 'wfield_type="IMAGE_MAP" fract_dragon_wf="0.5"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" fract_dragon_wf_xseed="1.4"', 1),
             b"fract_dragon_wf parameters require a fract_dragon_wf variation"),
            ("unknown-power", fd_default_text.replace('fract_dragon_wf="0.5"', 'fract_dragon_wf="0.5" fract_dragon_wf_power="2"', 1),
             b"unsupported xform attribute: fract_dragon_wf_power"),
            ("buddhabrot", fd_default_text.replace('fract_dragon_wf="0.5"', 'fract_dragon_wf="0.5" fract_dragon_wf_buddhabrot_mode="1"', 1),
             b"unsupported fract_dragon_wf buddhabrot_mode"),
            ("zero-iter", fd_default_text.replace('fract_dragon_wf="0.5"', 'fract_dragon_wf="0.5" fract_dragon_wf_max_iter="0.49"', 1),
             b"unsupported fract_dragon_wf max_iter"),
            ("huge-iter", fd_default_text.replace('fract_dragon_wf="0.5"', 'fract_dragon_wf="0.5" fract_dragon_wf_max_iter="1001"', 1),
             b"unsupported fract_dragon_wf max_iter"),
            ("huge-clip", fd_default_text.replace('fract_dragon_wf="0.5"', 'fract_dragon_wf="0.5" fract_dragon_wf_max_clip_iter="65"', 1),
             b"unsupported fract_dragon_wf max_clip_iter"),
            ("scene-budget", unscaled_text.replace(
                "</flame>",
                '  <finalxform weight="0.0" color="0.0" symmetry="0.0" fract_dragon_wf="0.5" fract_dragon_wf_fx_priority="0" '
                'fract_dragon_wf_max_iter="1000" fract_dragon_wf_max_clip_iter="64" coefs="1 0 0 1 0 0" />\n'
                '  <finalxform weight="0.0" color="0.0" symmetry="0.0" fract_dragon_wf="0.5" fract_dragon_wf_fx_priority="0" '
                'fract_dragon_wf_max_iter="1000" fract_dragon_wf_max_clip_iter="64" coefs="1 0 0 1 0 0" />\n</flame>',
                1,
            ),
             b"unsupported scene escape fractal iteration budget"),
            ("non-finite", fd_default_text.replace('fract_dragon_wf="0.5"', 'fract_dragon_wf="0.5" fract_dragon_wf_xseed="NaN"', 1),
             b"invalid fract_dragon_wf_xseed"),
            ("neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted", fd_default_text.replace('fract_dragon_wf="0.5"', "fract_dragon_wf='0.5'", 1),
             b"fract_dragon_wf requires canonical double-quoted attributes"),
            ("xml-comment", fd_default_text.replace('</flame>', '<!-- note --></flame>', 1),
             b"fract_dragon_wf requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-fd-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-fd-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"fract_dragon_wf must reject unsupported {tag} before writing output")
        print("solid fract_dragon_wf: Rust matches Java across 8 positive controls "
              "(default, explicit OFF, corpus params+z_logscale, logscale off, z_fill off, color_only, neg amount, final); "
              "16 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_14():
        # fract_pearls_wf (native priority 0) + enforced post curl3D (priority 1) in shadow-free solids.
        fp_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="1" fract_pearls_wf="0.5" fract_pearls_wf_fx_priority="0"',
            1,
        )
        fp_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="1" fract_pearls_wf="0.5" fract_pearls_wf_fx_priority="0"',
            1,
        )
        fp_corpus_post_curl = unscaled_text.replace(
            'linear3D="1"',
            'fract_pearls_wf="0.508" fract_pearls_wf_fx_priority="0" fract_pearls_wf_max_iter="100" '
            'fract_pearls_wf_xmin="-2.0" fract_pearls_wf_xmax="2.0" fract_pearls_wf_ymin="-2.0" fract_pearls_wf_ymax="2.0" '
            'fract_pearls_wf_buddhabrot_mode="-6" fract_pearls_wf_xseed="0.0" fract_pearls_wf_yseed="-0.31" '
            'fract_pearls_wf_direct_color="1" fract_pearls_wf_scalez="5.0" fract_pearls_wf_clip_iter_min="1" '
            'fract_pearls_wf_clip_iter_max="-5" fract_pearls_wf_max_clip_iter="3" fract_pearls_wf_buddhabrot_min_iter="7" '
            'fract_pearls_wf_scale="2.45" fract_pearls_wf_offsetx="0.0" fract_pearls_wf_offsety="0.0" '
            'fract_pearls_wf_offsetz="0.14" fract_pearls_wf_z_fill="1.0" fract_pearls_wf_z_logscale="1" '
            'curl3D="0.35" curl3D_fx_priority="1" curl3D_cx="0.05" curl3D_cy="-0.08" curl3D_cz="0.04"',
            1,
        )
        fp_post_curl_linear = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.7" curl3D="0.25" curl3D_fx_priority="1" curl3D_cx="0.12" curl3D_cy="-0.08" curl3D_cz="0.05"',
            1,
        )
        fp_ord_curl_linear = fp_post_curl_linear.replace('curl3D_fx_priority="1"', 'curl3D_fx_priority="0"', 1)
        fp_logscale_off = fp_corpus_post_curl.replace('fract_pearls_wf_z_logscale="1"', 'fract_pearls_wf_z_logscale="0"', 1)
        fp_color_only = fp_default_text.replace(
            'fract_pearls_wf="0.5"',
            'fract_pearls_wf="0.5" fract_pearls_wf_color_only="1" fract_pearls_wf_clip_iter_min="0" fract_pearls_wf_clip_iter_max="0"',
            1,
        )
        fp_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
            'fract_pearls_wf="0.35" fract_pearls_wf_fx_priority="0" fract_pearls_wf_z_logscale="1" '
            'curl3D="0.15" curl3D_fx_priority="1" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (fp_default_text == unscaled_text or fp_explicit_off == explicit_off_text
                or fp_corpus_post_curl == unscaled_text or fp_post_curl_linear == unscaled_text
                or fp_ord_curl_linear == fp_post_curl_linear or fp_logscale_off == fp_corpus_post_curl
                or fp_color_only == fp_default_text or fp_final_text == unscaled_text):
            raise oracle.OracleError("missing synthetic fract_pearls_wf / post curl3D fixture anchor")
        fp_captures = {}
        for fp_tag, fp_xml in (
            ("fp-default", fp_default_text),
            ("fp-explicit-off", fp_explicit_off),
            ("fp-corpus-post-curl", fp_corpus_post_curl),
            ("fp-post-curl-linear", fp_post_curl_linear),
            ("fp-ord-curl-linear", fp_ord_curl_linear),
            ("fp-logscale-off", fp_logscale_off),
            ("fp-color-only", fp_color_only),
            ("fp-final", fp_final_text),
        ):
            src = work / f"solid-{fp_tag}.flame"
            src.write_text(fp_xml, encoding="utf-8")
            exp = run(f"{fp_tag}-a", src)
            if exp != run(f"{fp_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{fp_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{fp_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{fp_tag}: Rust solid raster or RGB differs from pinned Java")
            fp_captures[fp_tag] = exp
        if fp_captures["fp-default"] != fp_captures["fp-explicit-off"]:
            raise oracle.OracleError("fract_pearls_wf omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("fp-default", "fp-corpus-post-curl", "corpus pearls+post-curl3D vs default"),
            ("fp-post-curl-linear", "fp-ord-curl-linear", "post curl3D priority 1 vs ordinary priority 0"),
            ("fp-corpus-post-curl", "fp-logscale-off", "z_logscale=1 vs z_logscale=0"),
            ("fp-default", "fp-color-only", "color_only=1 vs default"),
        ):
            if any(a == b for a, b in zip(fp_captures[left], fp_captures[right])):
                raise oracle.OracleError(f"fract_pearls_wf {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("priority-pre", fp_default_text.replace('fract_pearls_wf_fx_priority="0"', 'fract_pearls_wf_fx_priority="-2"', 1),
             b"unsupported fract_pearls_wf priority override"),
            ("priority-post", fp_default_text.replace('fract_pearls_wf_fx_priority="0"', 'fract_pearls_wf_fx_priority="2"', 1),
             b"unsupported fract_pearls_wf priority override"),
            ("bad-shadow", fp_default_text.replace('sld_render_enabled="1"',
                                             'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", fp_default_text.replace('fract_pearls_wf="0.5"', 'wfield_type="IMAGE_MAP" fract_pearls_wf="0.5"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" fract_pearls_wf_xseed="0.0"', 1),
             b"fract_pearls_wf parameters require a fract_pearls_wf variation"),
            ("unknown-power", fp_default_text.replace('fract_pearls_wf="0.5"', 'fract_pearls_wf="0.5" fract_pearls_wf_power="2"', 1),
             b"unsupported xform attribute: fract_pearls_wf_power"),
            ("buddhabrot", fp_default_text.replace('fract_pearls_wf="0.5"', 'fract_pearls_wf="0.5" fract_pearls_wf_buddhabrot_mode="1"', 1),
             b"unsupported fract_pearls_wf buddhabrot_mode"),
            ("zero-iter", fp_default_text.replace('fract_pearls_wf="0.5"', 'fract_pearls_wf="0.5" fract_pearls_wf_max_iter="0"', 1),
             b"unsupported fract_pearls_wf max_iter"),
            ("huge-iter", fp_default_text.replace('fract_pearls_wf="0.5"', 'fract_pearls_wf="0.5" fract_pearls_wf_max_iter="1001"', 1),
             b"unsupported fract_pearls_wf max_iter"),
            ("huge-clip", fp_default_text.replace('fract_pearls_wf="0.5"', 'fract_pearls_wf="0.5" fract_pearls_wf_max_clip_iter="65"', 1),
             b"unsupported fract_pearls_wf max_clip_iter"),
            ("non-finite", fp_default_text.replace('fract_pearls_wf="0.5"', 'fract_pearls_wf="0.5" fract_pearls_wf_yseed="NaN"', 1),
             b"invalid fract_pearls_wf_yseed"),
            ("neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
            ("single-quoted", fp_default_text.replace('fract_pearls_wf="0.5"', "fract_pearls_wf='0.5'", 1),
             b"fract_pearls_wf requires canonical double-quoted attributes"),
            ("xml-comment", fp_default_text.replace('</flame>', '<!-- note --></flame>', 1),
             b"fract_pearls_wf requires canonical double-quoted attributes"),
            ("adjacent-xform", fp_default_text.replace('/>\n  <xform', '/><xform', 1),
             b"fract_pearls_wf requires canonical double-quoted attributes"),
            ("adjacent-final", fp_default_text.replace(
                '/>\n  <xform',
                '/><finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" linear3D_fx_priority="0" '
                'coefs="1 0 0 1 0 0" />\n  <xform',
                1,
            ),
             b"fract_pearls_wf requires canonical double-quoted attributes"),
            ("scene-budget", fp_default_text.replace(
                'fract_pearls_wf="0.5"',
                'fract_pearls_wf="0.5" fract_pearls_wf_max_iter="1000" fract_pearls_wf_max_clip_iter="64"',
                1,
            ).replace(
                "</flame>",
                '  <finalxform weight="0.0" color="0.0" symmetry="0.0" fract_pearls_wf="0.5" fract_pearls_wf_fx_priority="0" '
                'fract_pearls_wf_max_iter="1000" fract_pearls_wf_max_clip_iter="64" coefs="1 0 0 1 0 0" />\n</flame>',
                1,
            ),
             b"unsupported scene escape fractal iteration budget"),
            ("post-curl3d-bad-shadow", fp_post_curl_linear.replace('sld_render_enabled="1"',
                                                             'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("post-curl3d-weighted", fp_post_curl_linear.replace('curl3D="0.25"', 'wfield_type="IMAGE_MAP" curl3D="0.25"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("post-curl3d-pre", fp_post_curl_linear.replace('curl3D_fx_priority="1"', 'curl3D_fx_priority="-2"', 1),
             b"unsupported curl3D priority override"),
            ("post-curl3d-neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
        ):
            source = work / f"solid-fp-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-fp-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"fract_pearls_wf / post curl3D must reject unsupported {tag} before writing output")
        print("solid fract_pearls_wf + post curl3D: Rust matches Java across 8 positive controls "
              "(default, explicit OFF, corpus+post-curl3D, post vs ordinary curl3D, logscale off, color_only, final); "
              "23 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_15():
        # hypertile3D2, poincare3D, ovoid3d, taurus (native priority 0, pure 3D) in shadow-free solids.
        ht_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" hypertile3D2="0.6"',
            1,
        )
        ht_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.5" hypertile3D2="0.6" hypertile3D2_fx_priority="0"',
            1,
        )
        ht_p3_q3_clamp = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" hypertile3D2="0.6" hypertile3D2_p="1" hypertile3D2_q="2"',
            1,
        )
        ht_p3_q3_exact = ht_p3_q3_clamp.replace('hypertile3D2_p="1" hypertile3D2_q="2"',
                                                'hypertile3D2_p="3" hypertile3D2_q="3"', 1)
        ht_pq_frac = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" hypertile3D2="0.6" hypertile3D2_p="4.6" hypertile3D2_q="3.4"',
            1,
        )
        ht_pq_round = ht_pq_frac.replace('hypertile3D2_p="4.6" hypertile3D2_q="3.4"',
                                         'hypertile3D2_p="5" hypertile3D2_q="3"', 1)
        ht_poincare_default = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" hypertile3D2="0.4" poincare3D="0.35"',
            1,
        )
        ht_poincare_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" hypertile3D2="0.4" hypertile3D2_fx_priority="0" hypertile3D2_p="4" hypertile3D2_q="5" '
            'poincare3D="0.35" poincare3D_fx_priority="0" poincare3D_r="0.25" poincare3D_a="0.3" poincare3D_b="-0.2"',
            1,
        )
        ht_ovoid_default = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.6" ovoid3d="0.25"',
            1,
        )
        ht_ovoid_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.6" ovoid3d="0.25" ovoid3d_fx_priority="0" ovoid3d_x="0.8" ovoid3d_y="1.1" ovoid3d_z="0.7"',
            1,
        )
        ht_taurus_default = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" hypertile3D2="0.4" taurus="0.06"',
            1,
        )
        ht_taurus_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" hypertile3D2="0.4" hypertile3D2_fx_priority="0" '
            'taurus="0.06" taurus_fx_priority="0" taurus_r="3.0" taurus_n="5.0" taurus_inv="1.5" taurus_sor="1.0"',
            1,
        )
        ht_taurus_sor = ht_taurus_text.replace('taurus_sor="1.0"', 'taurus_sor="0.4"', 1)
        ht_taurus_zero = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" taurus="0" taurus_sor="0.4"',
            1,
        )
        ht_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.8" linear3D_fx_priority="0" '
            'poincare3D="0.2" poincare3D_fx_priority="0" poincare3D_r="0.15" poincare3D_a="0.2" poincare3D_b="0.1" '
            'ovoid3d="-0.14" ovoid3d_fx_priority="0" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (ht_default_text == unscaled_text or ht_explicit_off == explicit_off_text
                or ht_p3_q3_clamp == unscaled_text or ht_p3_q3_exact == ht_p3_q3_clamp
                or ht_pq_frac == unscaled_text or ht_pq_round == ht_pq_frac
                or ht_poincare_default == unscaled_text or ht_poincare_text == unscaled_text
                or ht_ovoid_default == unscaled_text or ht_ovoid_text == unscaled_text
                or ht_taurus_default == unscaled_text or ht_taurus_text == unscaled_text
                or ht_taurus_sor == ht_taurus_text or ht_taurus_zero == unscaled_text
                or ht_final_text == unscaled_text):
            raise oracle.OracleError("missing synthetic hypertile3D2/poincare3D/ovoid3d/taurus fixture anchor")
        ht_captures = {}
        for ht_tag, ht_xml in (
            ("ht-default", ht_default_text),
            ("ht-explicit-off", ht_explicit_off),
            ("ht-p3-q3-clamp", ht_p3_q3_clamp),
            ("ht-p3-q3-exact", ht_p3_q3_exact),
            ("ht-pq-frac", ht_pq_frac),
            ("ht-pq-round", ht_pq_round),
            ("ht-poincare-default", ht_poincare_default),
            ("ht-poincare", ht_poincare_text),
            ("ht-ovoid-default", ht_ovoid_default),
            ("ht-ovoid", ht_ovoid_text),
            ("ht-taurus-default", ht_taurus_default),
            ("ht-taurus", ht_taurus_text),
            ("ht-taurus-sor", ht_taurus_sor),
            ("ht-taurus-zero", ht_taurus_zero),
            ("ht-final", ht_final_text),
        ):
            src = work / f"solid-{ht_tag}.flame"
            src.write_text(ht_xml, encoding="utf-8")
            exp = run(f"{ht_tag}-a", src)
            if exp != run(f"{ht_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{ht_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{ht_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{ht_tag}: Rust solid raster or RGB differs from pinned Java")
            ht_captures[ht_tag] = exp
        if ht_captures["ht-default"] != ht_captures["ht-explicit-off"]:
            raise oracle.OracleError("hypertile3D2 omitted vs explicit OFF must match identically")
        if ht_captures["ht-p3-q3-clamp"] != ht_captures["ht-p3-q3-exact"]:
            raise oracle.OracleError("hypertile3D2 p,q < 3 must clamp to 3")
        if ht_captures["ht-pq-frac"] != ht_captures["ht-pq-round"]:
            raise oracle.OracleError("hypertile3D2 fractional p,q must match Java Tools.FTOI rounding")
        if ht_captures["ht-taurus-default"] != ht_captures["ht-taurus"]:
            raise oracle.OracleError("taurus omitted defaults must match explicit defaults")
        for left, right, reason in (
            ("ht-default", "ht-p3-q3-exact", "p=3,q=3 (r<=0) vs default p=3,q=7"),
            ("ht-default", "ht-pq-round", "p=5,q=3 vs default p=3,q=7"),
            ("ht-poincare-default", "ht-poincare", "poincare3D defaults vs explicit params"),
            ("ht-ovoid-default", "ht-ovoid", "ovoid3d defaults vs explicit params"),
            ("ht-default", "ht-poincare", "hypertile3D2+poincare3D vs hypertile3D2 alone"),
            ("ht-default", "ht-ovoid", "ovoid3d vs hypertile3D2"),
            ("ht-default", "ht-taurus", "hypertile3D2+taurus vs hypertile3D2 alone"),
            ("ht-taurus", "ht-taurus-sor", "taurus sor=0.4 vs sor=1.0"),
        ):
            if any(a == b for a, b in zip(ht_captures[left], ht_captures[right])):
                raise oracle.OracleError(f"hypertile3D2 cluster {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("ht-prio", ht_explicit_off.replace('hypertile3D2_fx_priority="0"', 'hypertile3D2_fx_priority="-2"', 1),
             b"unsupported hypertile3D2 priority override"),
            ("ht-bad-shadow", ht_default_text.replace('sld_render_enabled="1"',
                                                'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("ht-weighted", ht_default_text.replace('hypertile3D2="0.6"', 'wfield_type="IMAGE_MAP" hypertile3D2="0.6"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("ht-orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" hypertile3D2_p="4"', 1),
             b"hypertile3D2 parameters require a hypertile3D2 variation"),
            ("ht-unknown-param", ht_default_text.replace('hypertile3D2="0.6"', 'hypertile3D2="0.6" hypertile3D2_bogus="1"', 1),
             b"unsupported xform attribute: hypertile3D2_bogus"),
            ("ht-non-finite", ht_default_text.replace('hypertile3D2="0.6"', 'hypertile3D2="0.6" hypertile3D2_q="NaN"', 1),
             b"invalid hypertile3D2_q"),
            ("ht-single-quoted", ht_default_text.replace('hypertile3D2="0.6"', "hypertile3D2='0.6'", 1),
             b"hypertile3D2 requires canonical double-quoted attributes"),
            ("pc-prio", ht_poincare_text.replace('poincare3D_fx_priority="0"', 'poincare3D_fx_priority="-2"', 1),
             b"unsupported poincare3D priority override"),
            ("pc-orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" poincare3D_r="0.1"', 1),
             b"poincare3D parameters require a poincare3D variation"),
            ("pc-bad-shadow", ht_poincare_text.replace('sld_render_enabled="1"',
                                                 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("ov-prio", ht_ovoid_text.replace('ovoid3d_fx_priority="0"', 'ovoid3d_fx_priority="2"', 1),
             b"unsupported ovoid3d priority override"),
            ("ov-orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" ovoid3d_x="0.92"', 1),
             b"ovoid3d parameters require an ovoid3d variation"),
            ("ta-prio", ht_taurus_text.replace('taurus_fx_priority="0"', 'taurus_fx_priority="2"', 1),
             b"unsupported taurus priority override"),
            ("ta-orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" taurus_r="3.0"', 1),
             b"taurus parameters require a taurus variation"),
            ("ta-neg-weight", unscaled_text.replace('weight="1"', 'weight="-1"', 1),
             b"invalid xform weight, color or variation amounts"),
        ):
            source = work / f"solid-ht-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-ht-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"hypertile3D2 cluster must reject unsupported {tag} before writing output")
        print("solid hypertile3D2/poincare3D/ovoid3d/taurus: Rust matches Java across 15 positive controls "
              "(default, explicit OFF, p/q<3 clamp, p/q fractional rounding, poincare3D, ovoid3d, taurus defaults/sor/zero-amount, final); "
              "18 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_16():
        # bubbleT3D (native priority 0, pure 3D) in shadow-free solids.
        bt_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" bubbleT3D="0.7"',
            1,
        )
        bt_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.5" bubbleT3D="0.7" bubbleT3D_fx_priority="0"',
            1,
        )
        bt_stripes_sym = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" bubbleT3D="-0.512" bubbleT3D_fx_priority="0" bubbleT3D_number_of_stripes="4" '
            'bubbleT3D_ratio_of_stripes="2.0" bubbleT3D_angle_of_hole="-5.08" bubbleT3D_exponent_z="-3.62" '
            'bubbleT3D_symmetry_z="1" bubbleT3D_modus_blur="0"',
            1,
        )
        bt_blur_ratio1 = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" bubbleT3D="0.7" bubbleT3D_number_of_stripes="6" bubbleT3D_ratio_of_stripes="1.0" '
            'bubbleT3D_angle_of_hole="110.0" bubbleT3D_exponent_z="1.0" bubbleT3D_symmetry_z="0" bubbleT3D_modus_blur="1"',
            1,
        )
        bt_blur_ratio_non1 = bt_blur_ratio1.replace('bubbleT3D_ratio_of_stripes="1.0"',
                                                    'bubbleT3D_ratio_of_stripes="0.6"', 1)
        bt_blur_sym_hole = bt_blur_ratio_non1.replace('bubbleT3D_symmetry_z="0"',
                                                      'bubbleT3D_symmetry_z="1"', 1)
        bt_inv_hole_blur = bt_blur_ratio1.replace('bubbleT3D_angle_of_hole="110.0"',
                                                  'bubbleT3D_angle_of_hole="-110.0"', 1)
        bt_inv_hole_mask = bt_inv_hole_blur.replace('bubbleT3D_modus_blur="1"',
                                                    'bubbleT3D_modus_blur="0"', 1)
        bt_exp_gt2 = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" bubbleT3D="0.7" bubbleT3D_exponent_z="3.0" bubbleT3D_angle_of_hole="110.0"',
            1,
        )
        bt_exp_eq2 = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" bubbleT3D="0.7" bubbleT3D_exponent_z="2.0" bubbleT3D_angle_of_hole="93.8570124176146"',
            1,
        )
        bt_neg_stripes = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.5" bubbleT3D="0.7" bubbleT3D_number_of_stripes="-3"',
            1,
        )
        bt_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.7" linear3D_fx_priority="0" '
            'bubbleT3D="0.35" bubbleT3D_number_of_stripes="3" bubbleT3D_ratio_of_stripes="1.4" '
            'bubbleT3D_angle_of_hole="110.0" bubbleT3D_exponent_z="1.0" bubbleT3D_symmetry_z="1" '
            'bubbleT3D_modus_blur="1" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (bt_default_text == unscaled_text or bt_explicit_off == explicit_off_text
                or bt_stripes_sym == unscaled_text or bt_blur_ratio1 == unscaled_text
                or bt_blur_ratio_non1 == bt_blur_ratio1 or bt_blur_sym_hole == bt_blur_ratio_non1
                or bt_inv_hole_blur == bt_blur_ratio1 or bt_inv_hole_mask == bt_inv_hole_blur
                or bt_exp_gt2 == unscaled_text or bt_exp_eq2 == unscaled_text
                or bt_neg_stripes == unscaled_text or bt_final_text == unscaled_text):
            raise oracle.OracleError("missing synthetic bubbleT3D fixture anchor")
        bt_captures = {}
        for bt_tag, bt_xml in (
            ("bt-default", bt_default_text),
            ("bt-explicit-off", bt_explicit_off),
            ("bt-stripes-sym", bt_stripes_sym),
            ("bt-blur-ratio1", bt_blur_ratio1),
            ("bt-blur-ratio-non1", bt_blur_ratio_non1),
            ("bt-blur-sym-hole", bt_blur_sym_hole),
            ("bt-inv-hole-blur", bt_inv_hole_blur),
            ("bt-inv-hole-mask", bt_inv_hole_mask),
            ("bt-exp-gt2", bt_exp_gt2),
            ("bt-exp-eq2", bt_exp_eq2),
            ("bt-neg-stripes", bt_neg_stripes),
            ("bt-final", bt_final_text),
        ):
            src = work / f"solid-{bt_tag}.flame"
            src.write_text(bt_xml, encoding="utf-8")
            exp = run(f"{bt_tag}-a", src)
            if exp != run(f"{bt_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{bt_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{bt_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{bt_tag}: Rust solid raster or RGB differs from pinned Java")
            bt_captures[bt_tag] = exp
        if bt_captures["bt-default"] != bt_captures["bt-explicit-off"]:
            raise oracle.OracleError("bubbleT3D omitted vs explicit OFF must match identically")
        if bt_captures["bt-default"] != bt_captures["bt-neg-stripes"]:
            raise oracle.OracleError("bubbleT3D negative number_of_stripes must clamp to 0")
        for left, right, reason in (
            ("bt-default", "bt-stripes-sym", "stripes+sym+neg-exp vs default"),
            ("bt-blur-ratio1", "bt-blur-ratio-non1", "modus_blur ratio=1 vs ratio=0.6"),
            ("bt-blur-ratio-non1", "bt-blur-sym-hole", "symmetry_z=0 vs symmetry_z=1"),
            ("bt-blur-ratio1", "bt-inv-hole-blur", "positive vs negative angle_of_hole"),
            ("bt-inv-hole-blur", "bt-inv-hole-mask", "inv_hole modus_blur=1 vs modus_blur=0"),
            ("bt-default", "bt-exp-gt2", "exponent_z=3.0 vs default"),
            ("bt-default", "bt-exp-eq2", "exponent_z=2.0 vs default"),
        ):
            if any(a == b for a, b in zip(bt_captures[left], bt_captures[right])):
                raise oracle.OracleError(f"bubbleT3D {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("prio", bt_explicit_off.replace('bubbleT3D_fx_priority="0"', 'bubbleT3D_fx_priority="2"', 1),
             b"unsupported bubbleT3D priority override"),
            ("bad-shadow", bt_default_text.replace('sld_render_enabled="1"',
                                             'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", bt_default_text.replace('bubbleT3D="0.7"', 'wfield_type="IMAGE_MAP" bubbleT3D="0.7"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" bubbleT3D_exponent_z="2.0"', 1),
             b"bubbleT3D parameters require a bubbleT3D variation"),
            ("alt-exponentZ", bt_default_text.replace('bubbleT3D="0.7"', 'bubbleT3D="0.7" exponentZ="2.0"', 1),
             b"unsupported xform attribute: exponentZ"),
            ("alt-symmetryZ", bt_default_text.replace('bubbleT3D="0.7"', 'bubbleT3D="0.7" _symmetryZ="1"', 1),
             b"unsupported xform attribute: _symmetryZ"),
            ("alt-modusBlur", bt_default_text.replace('bubbleT3D="0.7"', 'bubbleT3D="0.7" _modusBlur="1"', 1),
             b"unsupported xform attribute: _modusBlur"),
            ("stripes-cap", bt_default_text.replace('bubbleT3D="0.7"', 'bubbleT3D="0.7" bubbleT3D_number_of_stripes="257"', 1),
             b"unsupported bubbleT3D_number_of_stripes"),
            ("non-finite", bt_default_text.replace('bubbleT3D="0.7"', 'bubbleT3D="0.7" bubbleT3D_exponent_z="NaN"', 1),
             b"invalid bubbleT3D_exponent_z"),
            ("single-quoted", bt_default_text.replace('bubbleT3D="0.7"', "bubbleT3D='0.7'", 1),
             b"bubbleT3D requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-bt-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-bt-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"bubbleT3D must reject unsupported {tag} before writing output")
        print("solid bubbleT3D: Rust matches Java across 12 positive controls "
              "(default, explicit OFF, stripes+sym, blur ratio=1/non-1/sym/inv-hole/inv-mask, exp=2/3, neg-stripes clamp, final); "
              "11 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_17():
        # brownian_js (native priority 0, VARTYPE_2D simulation with deterministic explicit nonzero seed) in shadow-free solids.
        br_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" brownian_js="0.6" brownian_js_seed="644"',
            1,
        )
        br_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.4" brownian_js="0.6" brownian_js_fx_priority="0" brownian_js_seed="644"',
            1,
        )
        br_corpus_params = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" brownian_js="0.6" brownian_js_fx_priority="0" brownian_js_level="5" '
            'brownian_js_variation="15.192000000000004" brownian_js_seed="644" '
            'brownian_js_line_thickness="0.5" brownian_js_show_lines="1.0" '
            'brownian_js_show_points="0.0" brownian_js_point_thickness="3.0"',
            1,
        )
        br_reordered = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" brownian_js="0.6" brownian_js_seed="644" brownian_js_point_thickness="3.0" '
            'brownian_js_variation="15.192000000000004" brownian_js_level="5" '
            'brownian_js_show_points="0.0" brownian_js_show_lines="1.0" brownian_js_line_thickness="0.5"',
            1,
        )
        br_points_only = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" brownian_js="0.6" brownian_js_level="5" brownian_js_seed="644" '
            'brownian_js_show_lines="0.0" brownian_js_show_points="1.0" brownian_js_point_thickness="4.0"',
            1,
        )
        br_points_zero_thick = br_points_only.replace('brownian_js_point_thickness="4.0"',
                                                      'brownian_js_point_thickness="0.0"', 1)
        br_mixed_neg_seed = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" brownian_js="0.6" brownian_js_level="5" brownian_js_seed="-42" '
            'brownian_js_line_thickness="0.0" brownian_js_show_lines="0.6" '
            'brownian_js_show_points="0.4" brownian_js_point_thickness="2.5"',
            1,
        )
        br_level_clamp0 = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" brownian_js="0.6" brownian_js_level="0" brownian_js_seed="644"',
            1,
        )
        br_level_clamp1 = br_level_clamp0.replace('brownian_js_level="0"', 'brownian_js_level="1"', 1)
        br_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.6" linear3D_fx_priority="0" '
            'brownian_js="0.35" brownian_js_level="4" brownian_js_variation="4.5" brownian_js_seed="77" '
            'coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (br_default_text == unscaled_text or br_explicit_off == explicit_off_text
                or br_corpus_params == unscaled_text or br_reordered == unscaled_text
                or br_points_only == unscaled_text or br_points_zero_thick == br_points_only
                or br_mixed_neg_seed == unscaled_text or br_level_clamp0 == unscaled_text
                or br_level_clamp1 == br_level_clamp0 or br_final_text == unscaled_text):
            raise oracle.OracleError("missing synthetic brownian_js fixture anchor")
        br_captures = {}
        for br_tag, br_xml in (
            ("br-default", br_default_text),
            ("br-explicit-off", br_explicit_off),
            ("br-corpus-params", br_corpus_params),
            ("br-reordered", br_reordered),
            ("br-points-only", br_points_only),
            ("br-points-zero-thick", br_points_zero_thick),
            ("br-mixed-neg-seed", br_mixed_neg_seed),
            ("br-level-clamp0", br_level_clamp0),
            ("br-level-clamp1", br_level_clamp1),
            ("br-final", br_final_text),
        ):
            src = work / f"solid-{br_tag}.flame"
            src.write_text(br_xml, encoding="utf-8")
            exp = run(f"{br_tag}-a", src)
            if exp != run(f"{br_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{br_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{br_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{br_tag}: Rust solid raster or RGB differs from pinned Java")
            br_captures[br_tag] = exp
        if br_captures["br-default"] != br_captures["br-explicit-off"]:
            raise oracle.OracleError("brownian_js omitted vs explicit OFF must match identically")
        if br_captures["br-corpus-params"] != br_captures["br-reordered"]:
            raise oracle.OracleError("brownian_js XML attribute order must match makeCopy paramNames replay")
        if br_captures["br-level-clamp0"] != br_captures["br-level-clamp1"]:
            raise oracle.OracleError("brownian_js level < 1 must clamp to 1")
        for left, right, reason in (
            ("br-default", "br-corpus-params", "level=5 variation=15.192 vs defaults"),
            ("br-corpus-params", "br-points-only", "points-only vs lines-only"),
            ("br-points-only", "br-points-zero-thick", "point_thickness=0 vs 4"),
            ("br-corpus-params", "br-mixed-neg-seed", "mixed line/dot + negative seed vs lines-only"),
        ):
            if any(a == b for a, b in zip(br_captures[left], br_captures[right])):
                raise oracle.OracleError(f"brownian_js {reason} must change raster and RGB")
        br_budget_xform = (
            '  <xform weight="0.5" color="0" symmetry="0" brownian_js="0.5" '
            'brownian_js_level="15" brownian_js_seed="644" coefs="1 0 0 1 0 0" />\n'
        )
        br_budget_xml = unscaled_text.replace("  <xform", br_budget_xform * 3 + "  <xform", 1)
        br_budget_final_xml = unscaled_text.replace(
            "  <xform", br_budget_xform * 2 + "  <xform", 1
        ).replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" brownian_js="0.5" '
            'brownian_js_level="1" brownian_js_seed="644" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        for tag, invalid, diagnostic in (
            ("missing-seed", unscaled_text.replace('linear3D="1"', 'linear3D="0.4" brownian_js="0.6"', 1),
             b"brownian_js requires an explicit nonzero brownian_js_seed"),
            ("zero-seed", br_default_text.replace('brownian_js_seed="644"', 'brownian_js_seed="0"', 1),
             b"brownian_js requires an explicit nonzero brownian_js_seed"),
            ("trunc-zero-seed", br_default_text.replace('brownian_js_seed="644"', 'brownian_js_seed="0.9"', 1),
             b"brownian_js requires an explicit nonzero brownian_js_seed"),
            ("prio", br_explicit_off.replace('brownian_js_fx_priority="0"', 'brownian_js_fx_priority="2"', 1),
             b"unsupported brownian_js priority override"),
            ("bad-shadow", br_default_text.replace('sld_render_enabled="1"',
                                             'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", br_default_text.replace('brownian_js="0.6"', 'wfield_type="IMAGE_MAP" brownian_js="0.6"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" brownian_js_seed="644"', 1),
             b"brownian_js parameters require a brownian_js variation"),
            ("unknown-param", br_default_text.replace('brownian_js="0.6"', 'brownian_js="0.6" brownian_js_bogus="1"', 1),
             b"unsupported xform attribute: brownian_js_bogus"),
            ("non-finite", br_default_text.replace('brownian_js="0.6"', 'brownian_js="0.6" brownian_js_variation="NaN"', 1),
             b"invalid brownian_js_variation"),
            ("single-quoted", br_default_text.replace('brownian_js="0.6"', "brownian_js='0.6'", 1),
             b"brownian_js requires canonical double-quoted attributes"),
            ("segment-budget", br_budget_xml,
             b"unsupported scene brownian_js segment budget"),
            ("segment-budget-final", br_budget_final_xml,
             b"unsupported scene brownian_js segment budget"),
        ):
            source = work / f"solid-br-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-br-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"brownian_js must reject unsupported {tag} before writing output")
        print("solid brownian_js: Rust matches Java across 10 positive controls "
              "(default, explicit OFF, corpus params, reordered attrs, points-only, point-thickness=0, mixed+neg-seed, level<1 clamp, final); "
              "13 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_18():
        # obj_mesh_wf (default cube when obj_filename is omitted or empty, native priority 0, VARTYPE_BASE_SHAPE) in shadow-free solids.
        om_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_wf="0.65"',
            1,
        )
        om_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_wf="0.65" obj_mesh_wf_fx_priority="0" obj_mesh_wf_obj_filename="" '
            'obj_mesh_wf_subdiv_level="2" obj_mesh_wf_subdiv_smooth_passes="12" '
            'obj_mesh_wf_subdiv_smooth_lambda="0.42" obj_mesh_wf_subdiv_smooth_mu="-0.45" '
            'obj_mesh_wf_colormap_filename="" obj_mesh_wf_displ_map_filename="" '
            'obj_mesh_wf_receive_only_shadows="0"',
            1,
        )
        om_scaled_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_wf="0.65" obj_mesh_wf_scale_x="1.4" obj_mesh_wf_scale_y="0.7" '
            'obj_mesh_wf_scale_z="1.2" obj_mesh_wf_offset_x="0.2" obj_mesh_wf_offset_y="-0.15" obj_mesh_wf_offset_z="0.1"',
            1,
        )
        om_final_text = unscaled_text.replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.6" linear3D_fx_priority="0" '
            'obj_mesh_wf="0.35" obj_mesh_wf_scale_x="0.8" obj_mesh_wf_scale_y="0.8" obj_mesh_wf_scale_z="0.8" '
            'coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (om_default_text == unscaled_text or om_explicit_off == explicit_off_text
                or om_scaled_text == unscaled_text or om_final_text == unscaled_text):
            raise oracle.OracleError("missing synthetic obj_mesh_wf fixture anchor")
        om_captures = {}
        for om_tag, om_xml in (
            ("om-default", om_default_text),
            ("om-explicit-off", om_explicit_off),
            ("om-scaled", om_scaled_text),
            ("om-final", om_final_text),
        ):
            src = work / f"solid-{om_tag}.flame"
            src.write_text(om_xml, encoding="utf-8")
            exp = run(f"{om_tag}-a", src)
            if exp != run(f"{om_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{om_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{om_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{om_tag}: Rust solid raster or RGB differs from pinned Java")
            om_captures[om_tag] = exp
        if om_captures["om-default"] != om_captures["om-explicit-off"]:
            raise oracle.OracleError("obj_mesh_wf omitted vs explicit empty filename + subdiv must match default cube identically")
        if any(a == b for a, b in zip(om_captures["om-default"], om_captures["om-scaled"])):
            raise oracle.OracleError("obj_mesh_wf scale/offset must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("nonempty-obj", om_default_text.replace('obj_mesh_wf="0.65"', 'obj_mesh_wf="0.65" obj_mesh_wf_obj_filename="612E6F626A"', 1),
             b"unsupported non-empty obj_mesh_wf_obj_filename"),
            ("nonempty-cmap", om_default_text.replace('obj_mesh_wf="0.65"', 'obj_mesh_wf="0.65" obj_mesh_wf_colormap_filename="612E706E67"', 1),
             b"unsupported non-empty obj_mesh_wf_colormap_filename"),
            ("nonempty-dmap", om_default_text.replace('obj_mesh_wf="0.65"', 'obj_mesh_wf="0.65" obj_mesh_wf_displ_map_filename="612E706E67"', 1),
             b"unsupported non-empty obj_mesh_wf_displ_map_filename"),
            ("recv-shadows", om_default_text.replace('obj_mesh_wf="0.65"', 'obj_mesh_wf="0.65" obj_mesh_wf_receive_only_shadows="1"', 1),
             b"unsupported obj_mesh_wf_receive_only_shadows"),
            ("prio", om_explicit_off.replace('obj_mesh_wf_fx_priority="0"', 'obj_mesh_wf_fx_priority="2"', 1),
             b"unsupported obj_mesh_wf priority override"),
            ("bad-shadow", om_default_text.replace('sld_render_enabled="1"',
                                             'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", om_default_text.replace('obj_mesh_wf="0.65"', 'wfield_type="IMAGE_MAP" obj_mesh_wf="0.65"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" obj_mesh_wf_scale_x="1.2"', 1),
             b"obj_mesh_wf parameters require an obj_mesh_wf variation"),
            ("unknown-param", om_default_text.replace('obj_mesh_wf="0.65"', 'obj_mesh_wf="0.65" obj_mesh_wf_bogus="1"', 1),
             b"unsupported xform attribute: obj_mesh_wf_bogus"),
            ("non-finite", om_default_text.replace('obj_mesh_wf="0.65"', 'obj_mesh_wf="0.65" obj_mesh_wf_scale_x="NaN"', 1),
             b"invalid obj_mesh_wf_scale_x"),
            ("single-quoted", om_default_text.replace('obj_mesh_wf="0.65"', "obj_mesh_wf='0.65'", 1),
             b"obj_mesh_wf requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-om-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-om-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"obj_mesh_wf must reject unsupported {tag} before writing output")
        print("solid obj_mesh_wf: Rust matches Java across 4 positive controls "
              "(default cube, explicit OFF+empty filename+subdiv ignored, scale/offset, final); "
              "12 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_19():
        # obj_mesh_primitive_wf (25 non-mandelbulb bundled primitives, distributeFaces, interpolate+taubinSmooth) in shadow-free solids.
        omp_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_primitive_wf="0.65"',
            1,
        )
        omp_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_fx_priority="0" '
            'obj_mesh_primitive_wf_primitive="0" obj_mesh_primitive_wf_subdiv_level="0" '
            'obj_mesh_primitive_wf_colormap_filename="" obj_mesh_primitive_wf_displ_map_filename="" '
            'obj_mesh_primitive_wf_primitive_reference="3030" obj_mesh_primitive_wf_receive_only_shadows="0"',
            1,
        )
        omp_distribute_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive="6" '
            'obj_mesh_primitive_wf_subdiv_level="0"',
            1,
        )
        omp_subdiv_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive="11" '
            'obj_mesh_primitive_wf_subdiv_level="2" obj_mesh_primitive_wf_subdiv_smooth_passes="12" '
            'obj_mesh_primitive_wf_subdiv_smooth_lambda="0.42" obj_mesh_primitive_wf_subdiv_smooth_mu="-0.45" '
            'obj_mesh_primitive_wf_scale_x="1.2" obj_mesh_primitive_wf_scale_y="0.8" obj_mesh_primitive_wf_offset_z="0.1"',
            1,
        )
        omp_fallback_final = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive="1e20"',
            1,
        ).replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.6" linear3D_fx_priority="0" '
            'obj_mesh_primitive_wf="0.35" obj_mesh_primitive_wf_primitive="5" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (omp_default_text == unscaled_text or omp_explicit_off == explicit_off_text
                or omp_distribute_text == unscaled_text or omp_subdiv_text == unscaled_text
                or omp_fallback_final == unscaled_text):
            raise oracle.OracleError("missing synthetic obj_mesh_primitive_wf fixture anchor")
        omp_captures = {}
        for omp_tag, omp_xml in (
            ("omp-default", omp_default_text),
            ("omp-explicit-off", omp_explicit_off),
            ("omp-distribute", omp_distribute_text),
            ("omp-subdiv", omp_subdiv_text),
            ("omp-fallback-final", omp_fallback_final),
        ):
            src = work / f"solid-{omp_tag}.flame"
            src.write_text(omp_xml, encoding="utf-8")
            exp = run(f"{omp_tag}-a", src)
            if exp != run(f"{omp_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{omp_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{omp_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{omp_tag}: Rust solid raster or RGB differs from pinned Java")
            omp_captures[omp_tag] = exp
        if omp_captures["omp-default"] != omp_captures["omp-explicit-off"]:
            raise oracle.OracleError("obj_mesh_primitive_wf omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("omp-default", "omp-distribute", "ball vs gear15 distributeFaces"),
            ("omp-default", "omp-subdiv", "ball vs wedge subdiv=2+taubin"),
            ("omp-default", "omp-fallback-final", "ball vs out-of-range fallback + final box"),
        ):
            if any(a == b for a, b in zip(omp_captures[left], omp_captures[right])):
                raise oracle.OracleError(f"obj_mesh_primitive_wf {reason} must change raster and RGB")
        omp_scene_budget_xml = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive="0" '
            'obj_mesh_primitive_wf_subdiv_level="4" obj_mesh_primitive_wf_subdiv_smooth_passes="0"',
            1,
        ).replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" obj_mesh_primitive_wf="1" '
            'obj_mesh_primitive_wf_primitive="25" obj_mesh_primitive_wf_subdiv_level="2" '
            'obj_mesh_primitive_wf_subdiv_smooth_passes="0" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        for tag, invalid, diagnostic in (
            ("mandelbulb", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive="24"', 1),
             b"unsupported obj_mesh_primitive_wf_primitive: mandelbulb"),
            ("mandelbulb-round", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive="23.5"', 1),
             b"unsupported obj_mesh_primitive_wf_primitive: mandelbulb"),
            ("subdiv-budget", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive="25" obj_mesh_primitive_wf_subdiv_level="3"', 1),
             b"unsupported obj_mesh_primitive_wf subdivided face budget"),
            ("scene-budget", omp_scene_budget_xml,
             b"unsupported scene obj_mesh_primitive_wf subdivided face budget"),
            ("smooth-budget", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive="0" obj_mesh_primitive_wf_subdiv_level="4" obj_mesh_primitive_wf_subdiv_smooth_passes="24"', 1),
             b"unsupported scene obj_mesh_primitive_wf smoothing budget"),
            ("bad-ref", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_primitive_reference="F"', 1),
             b"invalid obj_mesh_primitive_wf_primitive_reference hex"),
            ("nonempty-cmap", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_colormap_filename="612E706E67"', 1),
             b"unsupported non-empty obj_mesh_primitive_wf_colormap_filename"),
            ("nonempty-dmap", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_displ_map_filename="612E706E67"', 1),
             b"unsupported non-empty obj_mesh_primitive_wf_displ_map_filename"),
            ("recv-shadows", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_receive_only_shadows="1"', 1),
             b"unsupported obj_mesh_primitive_wf_receive_only_shadows"),
            ("prio", omp_explicit_off.replace('obj_mesh_primitive_wf_fx_priority="0"', 'obj_mesh_primitive_wf_fx_priority="2"', 1),
             b"unsupported obj_mesh_primitive_wf priority override"),
            ("bad-shadow", omp_default_text.replace('sld_render_enabled="1"',
                                              'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'wfield_type="IMAGE_MAP" obj_mesh_primitive_wf="0.65"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" obj_mesh_primitive_wf_primitive="5"', 1),
             b"obj_mesh_primitive_wf parameters require an obj_mesh_primitive_wf variation"),
            ("unknown-param", omp_default_text.replace('obj_mesh_primitive_wf="0.65"', 'obj_mesh_primitive_wf="0.65" obj_mesh_primitive_wf_bogus="1"', 1),
             b"unsupported xform attribute: obj_mesh_primitive_wf_bogus"),
        ):
            source = work / f"solid-omp-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-omp-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"obj_mesh_primitive_wf must reject unsupported {tag} before writing output")
        print("solid obj_mesh_primitive_wf: Rust matches Java across 5 positive controls "
              "(default ball, explicit OFF, gear15 distributeFaces, wedge subdiv=2+taubin, out-of-range fallback+final box); "
              "15 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_20():
        # parplot2d_wf (safe MathLib formula evaluator + 47 presets) in shadow-free solids.
        pp_preset_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" parplot2d_wf="0.65" parplot2d_wf_preset_id="12" parplot2d_wf_use_preset="1" '
            f'parplot2d_wf_xformula="{hex_str("legacy^ignored")}"',
            1,
        )
        pp_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.35" parplot2d_wf="0.65" parplot2d_wf_fx_priority="0" '
            'parplot2d_wf_preset_id="12" parplot2d_wf_direct_color="1" parplot2d_wf_color_mode="3" '
            'parplot2d_wf_solid="1" parplot2d_wf_colormap_filename="" parplot2d_wf_displ_map_filename="" '
            'parplot2d_wf_preset_id_reference="FF"',
            1,
        )
        pp_custom_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" parplot2d_wf="0.65" parplot2d_wf_umin="-2.0" parplot2d_wf_umax="2.0" '
            'parplot2d_wf_vmin="-3.141592653589793" parplot2d_wf_vmax="3.141592653589793" '
            'parplot2d_wf_direct_color="1" parplot2d_wf_color_mode="1" parplot2d_wf_param_a="1.75" '
            f'parplot2d_wf_xformula="{hex_str("u*cos(v)")}" '
            f'parplot2d_wf_yformula="{hex_str("u*sin(v)")}" '
            f'parplot2d_wf_zformula="{hex_str("exp(-u*u)*sin(param_a*pi*u) + pow(1.2, u)*0.1")}"',
            1,
        )
        pp_solid0_final = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" parplot2d_wf="0.65" parplot2d_wf_preset_id="23" parplot2d_wf_solid="0" '
            'parplot2d_wf_direct_color="1" parplot2d_wf_color_mode="2"',
            1,
        ).replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.6" linear3D_fx_priority="0" '
            'parplot2d_wf="0.25" parplot2d_wf_preset_id="35" parplot2d_wf_param_a="3.0" '
            'parplot2d_wf_direct_color="1" parplot2d_wf_color_mode="0" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (pp_preset_text == unscaled_text or pp_explicit_off == explicit_off_text
                or pp_custom_text == unscaled_text or pp_solid0_final == unscaled_text):
            raise oracle.OracleError("missing synthetic parplot2d_wf fixture anchor")
        pp_captures = {}
        for pp_tag, pp_xml in (
            ("pp2d-preset", pp_preset_text),
            ("pp2d-explicit-off", pp_explicit_off),
            ("pp2d-custom-params", pp_custom_text),
            ("pp2d-solid0-final", pp_solid0_final),
        ):
            src = work / f"solid-{pp_tag}.flame"
            src.write_text(pp_xml, encoding="utf-8")
            exp = run(f"{pp_tag}-a", src)
            if exp != run(f"{pp_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{pp_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{pp_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{pp_tag}: Rust solid raster or RGB differs from pinned Java")
            pp_captures[pp_tag] = exp
        if pp_captures["pp2d-preset"] != pp_captures["pp2d-explicit-off"]:
            raise oracle.OracleError("parplot2d_wf omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("pp2d-preset", "pp2d-custom-params", "preset 12 vs custom formula+param_a"),
            ("pp2d-preset", "pp2d-solid0-final", "preset 12 vs solid=0 breather + final preset 35"),
        ):
            if any(a == b for a, b in zip(pp_captures[left], pp_captures[right])):
                raise oracle.OracleError(f"parplot2d_wf {reason} must change raster and RGB")
        pp_heavy_hex = hex_str("+".join(["sin(u)"] * 120))
        pp_heavy_final = (
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" parplot2d_wf="1" '
            'parplot2d_wf_umin="0" parplot2d_wf_umax="1" parplot2d_wf_vmin="0" parplot2d_wf_vmax="1" '
            f'parplot2d_wf_xformula="{pp_heavy_hex}" parplot2d_wf_yformula="{pp_heavy_hex}" '
            f'parplot2d_wf_zformula="{pp_heavy_hex}" coefs="1 0 0 1 0 0" />\n'
        )
        for tag, invalid, diagnostic in (
            ("legacy-caret", pp_custom_text.replace(hex_str("u*cos(v)"), hex_str("sin(2*v)*(cos(u))^2"), 1),
             b"unexpected trailing token in plot formula"),
            ("inc-op", pp_custom_text.replace(hex_str("u*cos(v)"), hex_str("++u"), 1),
             b"increment/decrement operators are not supported in plot formulas"),
            ("unknown-fn", pp_custom_text.replace(hex_str("u*cos(v)"), hex_str("abs(u)"), 1),
             b"unsupported plot formula function: abs"),
            ("scene-ops", unscaled_text.replace("</flame>", pp_heavy_final * 3 + "</flame>", 1),
             b"unsupported scene plot formula operation budget"),
            ("missing-preset-bounds", unscaled_text.replace(
                'linear3D="1"',
                f'linear3D="0.35" parplot2d_wf="0.65" parplot2d_wf_xformula="{hex_str("u")}" '
                f'parplot2d_wf_yformula="{hex_str("v")}" parplot2d_wf_zformula="{hex_str("0.0")}"', 1),
             b"parplot2d_wf without preset_id requires explicit u/v bounds"),
            ("missing-used-param", pp_custom_text.replace(' parplot2d_wf_param_a="1.75"', '', 1),
             b"parplot2d_wf without preset_id requires explicit referenced params"),
            ("bad-hex", pp_preset_text.replace(hex_str("legacy^ignored"), "F", 1),
             b"invalid parplot2d_wf_xformula hex"),
            ("nonempty-cmap", pp_preset_text.replace('parplot2d_wf="0.65"', 'parplot2d_wf="0.65" parplot2d_wf_colormap_filename="612E706E67"', 1),
             b"unsupported non-empty parplot2d_wf_colormap_filename"),
            ("nonempty-dmap", pp_preset_text.replace('parplot2d_wf="0.65"', 'parplot2d_wf="0.65" parplot2d_wf_displ_map_filename="612E706E67"', 1),
             b"unsupported non-empty parplot2d_wf_displ_map_filename"),
            ("prio", pp_explicit_off.replace('parplot2d_wf_fx_priority="0"', 'parplot2d_wf_fx_priority="2"', 1),
             b"unsupported parplot2d_wf priority override"),
            ("bad-shadow", pp_preset_text.replace('sld_render_enabled="1"',
                                            'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", pp_preset_text.replace('parplot2d_wf="0.65"', 'wfield_type="IMAGE_MAP" parplot2d_wf="0.65"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" parplot2d_wf_preset_id="12"', 1),
             b"parplot2d_wf parameters require a parplot2d_wf variation"),
        ):
            source = work / f"solid-pp2d-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-pp2d-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"parplot2d_wf must reject unsupported {tag} before writing output")
        print("solid parplot2d_wf: Rust matches Java across 4 positive controls "
              "(preset 12+legacy override, explicit OFF, custom formula+param_a+pow, solid=0 breather+final preset 35); "
              "14 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_21():
        # polarplot3d_wf (10 presets, spherical + cylindrical) and yplot3d_wf (7 presets) in shadow-free solids.
        polar_sph_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" polarplot3d_wf="0.65" polarplot3d_wf_preset_id="9" polarplot3d_wf_color_mode="4"',
            1,
        )
        polar_cyl_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.35" polarplot3d_wf="0.65" polarplot3d_wf_fx_priority="0" '
            'polarplot3d_wf_preset_id="6" polarplot3d_wf_cylindrical="1" polarplot3d_wf_color_mode="3" '
            'polarplot3d_wf_rmin="-2.0" polarplot3d_wf_rmax="2.0" '
            'polarplot3d_wf_colormap_filename="" polarplot3d_wf_displ_map_filename=""',
            1,
        )
        yplot_preset_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.35" yplot3d_wf="0.65" yplot3d_wf_fx_priority="0" '
            'yplot3d_wf_preset_id="3" yplot3d_wf_color_mode="4" yplot3d_wf_preset_id_reference="FF" '
            'yplot3d_wf_colormap_filename="" yplot3d_wf_displ_map_filename=""',
            1,
        )
        yplot_custom_final = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" yplot3d_wf="0.65" yplot3d_wf_xmin="-3.0" yplot3d_wf_xmax="2.0" '
            'yplot3d_wf_ymin="-4.0" yplot3d_wf_ymax="4.0" yplot3d_wf_zmin="-2.0" yplot3d_wf_zmax="2.0" '
            f'yplot3d_wf_direct_color="1" yplot3d_wf_color_mode="2" yplot3d_wf_formula="{hex_str("sin(z+7)*sin(x*5)")}"',
            1,
        ).replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.6" linear3D_fx_priority="0" '
            'polarplot3d_wf="0.25" polarplot3d_wf_preset_id="7" polarplot3d_wf_param_a="1.4" '
            'coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (polar_sph_text == unscaled_text or polar_cyl_off == explicit_off_text
                or yplot_preset_off == explicit_off_text or yplot_custom_final == unscaled_text):
            raise oracle.OracleError("missing synthetic polarplot3d_wf/yplot3d_wf fixture anchor")
        py_captures = {}
        for py_tag, py_xml in (
            ("polar-sph", polar_sph_text),
            ("polar-cyl-off", polar_cyl_off),
            ("yplot-preset-off", yplot_preset_off),
            ("yplot-custom-final", yplot_custom_final),
        ):
            src = work / f"solid-{py_tag}.flame"
            src.write_text(py_xml, encoding="utf-8")
            exp = run(f"{py_tag}-a", src)
            if exp != run(f"{py_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{py_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{py_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{py_tag}: Rust solid raster or RGB differs from pinned Java")
            py_captures[py_tag] = exp
        for left, right, reason in (
            ("polar-sph", "polar-cyl-off", "polar spherical vs cylindrical"),
            ("yplot-preset-off", "yplot-custom-final", "yplot preset 3 vs custom + final polar"),
        ):
            if any(a == b for a, b in zip(py_captures[left], py_captures[right])):
                raise oracle.OracleError(f"polarplot3d_wf/yplot3d_wf {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("polar-missing-cyl", unscaled_text.replace(
                'linear3D="1"',
                f'linear3D="0.35" polarplot3d_wf="0.65" polarplot3d_wf_tmin="-1" polarplot3d_wf_tmax="1" '
                f'polarplot3d_wf_umin="-1" polarplot3d_wf_umax="1" polarplot3d_wf_formula="{hex_str("t+u")}"', 1),
             b"polarplot3d_wf without preset_id requires explicit bounds and cylindrical"),
            ("polar-cmap", polar_sph_text.replace('polarplot3d_wf="0.65"', 'polarplot3d_wf="0.65" polarplot3d_wf_colormap_filename="612E706E67"', 1),
             b"unsupported non-empty polarplot3d_wf_colormap_filename"),
            ("polar-prio", polar_cyl_off.replace('polarplot3d_wf_fx_priority="0"', 'polarplot3d_wf_fx_priority="2"', 1),
             b"unsupported polarplot3d_wf priority override"),
            ("polar-bad-shadow", polar_sph_text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("polar-orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" polarplot3d_wf_preset_id="6"', 1),
             b"polarplot3d_wf parameters require a polarplot3d_wf variation"),
            ("yplot-missing-bounds", unscaled_text.replace(
                'linear3D="1"',
                f'linear3D="0.35" yplot3d_wf="0.65" yplot3d_wf_formula="{hex_str("x+z")}"', 1),
             b"yplot3d_wf without preset_id requires explicit x/y bounds"),
            ("yplot-dmap", yplot_preset_off.replace('yplot3d_wf_displ_map_filename=""', 'yplot3d_wf_displ_map_filename="612E706E67"', 1),
             b"unsupported non-empty yplot3d_wf_displ_map_filename"),
            ("yplot-prio", yplot_preset_off.replace('yplot3d_wf_fx_priority="0"', 'yplot3d_wf_fx_priority="2"', 1),
             b"unsupported yplot3d_wf priority override"),
            ("yplot-weighted", yplot_preset_off.replace('yplot3d_wf="0.65"', 'wfield_type="IMAGE_MAP" yplot3d_wf="0.65"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
        ):
            source = work / f"solid-py-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-py-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"polarplot3d_wf/yplot3d_wf must reject unsupported {tag} before writing output")
        print("solid polarplot3d_wf/yplot3d_wf: Rust matches Java across 4 positive controls "
              "(polar spherical, polar cylindrical OFF, yplot preset OFF, yplot custom+final polar); "
              "10 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_22():
        # waves2b (normal |pw| >= 1e-4, priority 0 and enforced post priority 1) in shadow-free solids.
        w2b_default_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.35" waves2b="0.65"',
            1,
        )
        w2b_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.35" waves2b="0.65" waves2b_fx_priority="0" waves2b_freqx="1.5" waves2b_freqy="2.5" '
            'waves2b_pwx="1.0" waves2b_pwy="1.5" waves2b_scalex="2.0" waves2b_scaleinfx="1.0" '
            'waves2b_scaley="0.75" waves2b_scaleinfy="1.5" waves2b_unity="1.0" waves2b_jacok="0.25" '
            'waves2b_description="FF"',
            1,
        )
        w2b_post_text = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.7" waves2b="0.35" waves2b_fx_priority="1" waves2b_pwx="1.0" waves2b_pwy="1.0" '
            'waves2b_freqx="2.0" waves2b_freqy="1.5" waves2b_unity="1.0"',
            1,
        )
        w2b_final_custom = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.4" waves2b="0.6" waves2b_pwx="1.25" waves2b_pwy="-0.75" waves2b_unity="10.5"',
            1,
        ).replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.5" linear3D_fx_priority="0" '
            'waves2b="0.4" waves2b_fx_priority="0" waves2b_pwx="1.0" waves2b_pwy="1.0" '
            'coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (w2b_default_text == unscaled_text or w2b_explicit_off == explicit_off_text
                or w2b_post_text == unscaled_text or w2b_final_custom == unscaled_text
                or "<finalxform " not in w2b_final_custom):
            raise oracle.OracleError("missing synthetic waves2b fixture anchor")
        w2b_captures = {}
        for w2b_tag, w2b_xml in (
            ("w2b-default", w2b_default_text),
            ("w2b-explicit-off", w2b_explicit_off),
            ("w2b-post", w2b_post_text),
            ("w2b-final-custom", w2b_final_custom),
        ):
            src = work / f"solid-{w2b_tag}.flame"
            src.write_text(w2b_xml, encoding="utf-8")
            exp = run(f"{w2b_tag}-a", src)
            if exp != run(f"{w2b_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{w2b_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{w2b_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{w2b_tag}: Rust solid raster or RGB differs from pinned Java")
            w2b_captures[w2b_tag] = exp
        if w2b_captures["w2b-default"] != w2b_captures["w2b-explicit-off"]:
            raise oracle.OracleError("waves2b omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("w2b-default", "w2b-post", "normal vs enforced post priority 1"),
            ("w2b-default", "w2b-final-custom", "default vs custom negative pwy + final"),
        ):
            if any(a == b for a, b in zip(w2b_captures[left], w2b_captures[right])):
                raise oracle.OracleError(f"waves2b {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("jacobi-x", w2b_default_text.replace('waves2b="0.65"', 'waves2b="0.65" waves2b_pwx="0"', 1),
             b"waves2b jacobi/bessel branches (|pw| < 1e-4) are unsupported"),
            ("bessel-x", w2b_default_text.replace('waves2b="0.65"', 'waves2b="0.65" waves2b_pwx="-1e-5"', 1),
             b"waves2b jacobi/bessel branches (|pw| < 1e-4) are unsupported"),
            ("jacobi-y", w2b_default_text.replace('waves2b="0.65"', 'waves2b="0.65" waves2b_pwy="5e-5"', 1),
             b"waves2b jacobi/bessel branches (|pw| < 1e-4) are unsupported"),
            ("bessel-y", w2b_default_text.replace('waves2b="0.65"', 'waves2b="0.65" waves2b_pwy="-5e-5"', 1),
             b"waves2b jacobi/bessel branches (|pw| < 1e-4) are unsupported"),
            ("bad-desc", w2b_explicit_off.replace('waves2b_description="FF"', 'waves2b_description="F"', 1),
             b"invalid waves2b_description hex"),
            ("bad-prio", w2b_explicit_off.replace('waves2b_fx_priority="0"', 'waves2b_fx_priority="-2"', 1),
             b"unsupported waves2b priority override"),
            ("bad-shadow", w2b_default_text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", w2b_default_text.replace('waves2b="0.65"', 'wfield_type="IMAGE_MAP" waves2b="0.65"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" waves2b_freqx="2"', 1),
             b"waves2b parameters require a waves2b variation"),
            ("unknown-param", w2b_default_text.replace('waves2b="0.65"', 'waves2b="0.65" waves2b_bogus="1"', 1),
             b"unsupported xform attribute: waves2b_bogus"),
            ("non-canonical", w2b_default_text.replace('waves2b="0.65"', "waves2b='0.65'", 1),
             b"waves2b requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-w2b-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-w2b-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"waves2b must reject unsupported {tag} before writing output")
        print("solid waves2b: Rust matches Java across 4 positive controls "
              "(default, explicit OFF, enforced post priority 1, custom negative pwy+final); "
              "12 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_23():
        # Small shadow-free solid variation batch: ztranslate, pre_blur3D, waves2_3D (prio 0 & 1),
        # spherical3D_wf, waves3_wf, post_curl3D.
        sb_default_text = unscaled_text.replace(
            'linear3D="1"',
            'pre_blur3D="0.12" linear3D="0.5" spherical3D_wf="0.45" ztranslate="0.25"',
            1,
        )
        sb_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            'pre_blur3D="0.12" pre_blur3D_fx_priority="-1" linear3D="0.5" '
            'spherical3D_wf="0.45" spherical3D_wf_fx_priority="0" spherical3D_wf_invert="0" '
            'spherical3D_wf_exponent="2.0" ztranslate="0.25" ztranslate_fx_priority="0"',
            1,
        )
        sb_waves3_postcurl = unscaled_text.replace(
            'preserve_z="1"',
            'preserve_z="0"',
            1,
        ).replace(
            'linear3D="1"',
            'linear3D="0.35" waves3_wf="0.65" waves3_wf_fx_priority="0" waves3_wf_scalex="0.4" '
            'waves3_wf_scaley="-0.3" waves3_wf_freqx="2.2" waves3_wf_freqy="-1.8" '
            'waves3_wf_use_cos_x="2" waves3_wf_use_cos_y="0.6" waves3_wf_dampx="0.25" waves3_wf_dampy="-0.15" '
            'post_curl3D="0.6" post_curl3D_fx_priority="1" post_curl3D_cx="0.2" post_curl3D_cy="-0.35" post_curl3D_cz="0.45"',
            1,
        ).replace(
            "</flame>",
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.5" linear3D_fx_priority="0" '
            'waves3_wf="0.35" waves3_wf_fx_priority="0" post_curl3D="0.4" post_curl3D_fx_priority="1" '
            'post_curl3D_cz="-0.5" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        sb_waves23d_sph_inv = unscaled_text.replace(
            'linear3D="1"',
            'spherical3D_wf="0.55" spherical3D_wf_invert="-1.6" spherical3D_wf_exponent="3.0" '
            'waves2_3D="0.45" waves2_3D_fx_priority="0" waves2_3D_freq="2.8" waves2_3D_scale="0.75"',
            1,
        ).replace(
            'bubble="0.25"',
            'bubble="0.25" waves2_3D="0.35" waves2_3D_fx_priority="1" waves2_3D_freq="3.4" waves2_3D_scale="0.8" '
            'post_curl3D="0.45" post_curl3D_fx_priority="1" post_curl3D_cz="-0.35"',
            1,
        )
        sb_single_ztrans = unscaled_text.replace('linear3D="1"', 'linear3D="0.5" ztranslate="0.25"', 1)
        if (sb_default_text == unscaled_text or sb_explicit_off == explicit_off_text
                or sb_waves3_postcurl == unscaled_text or 'preserve_z="0"' not in sb_waves3_postcurl
                or "<finalxform " not in sb_waves3_postcurl
                or sb_waves23d_sph_inv == unscaled_text or sb_waves23d_sph_inv.count("waves2_3D=") != 2
                or sb_single_ztrans == unscaled_text):
            raise oracle.OracleError("missing synthetic small-batch fixture anchor")
        sb_captures = {}
        for sb_tag, sb_xml in (
            ("sb-default", sb_default_text),
            ("sb-explicit-off", sb_explicit_off),
            ("sb-waves3-postcurl", sb_waves3_postcurl),
            ("sb-waves23d-sph-inv", sb_waves23d_sph_inv),
        ):
            src = work / f"solid-{sb_tag}.flame"
            src.write_text(sb_xml, encoding="utf-8")
            exp = run(f"{sb_tag}-a", src)
            if exp != run(f"{sb_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{sb_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{sb_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{sb_tag}: Rust solid raster or RGB differs from pinned Java")
            sb_captures[sb_tag] = exp
        if sb_captures["sb-default"] != sb_captures["sb-explicit-off"]:
            raise oracle.OracleError("small-batch omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("sb-default", "sb-waves3-postcurl", "pre_blur3D+ztranslate+spherical3D_wf vs waves3_wf+post_curl3D"),
            ("sb-default", "sb-waves23d-sph-inv", "default vs inverted spherical3D_wf + waves2_3D prio 0/1"),
        ):
            if any(a == b for a, b in zip(sb_captures[left], sb_captures[right])):
                raise oracle.OracleError(f"small-batch {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("preblur3d-prio", sb_explicit_off.replace('pre_blur3D_fx_priority="-1"', 'pre_blur3D_fx_priority="0"', 1),
             b"unsupported pre_blur3D priority override"),
            ("postcurl3d-prio", sb_waves3_postcurl.replace('post_curl3D_fx_priority="1"', 'post_curl3D_fx_priority="0"', 1),
             b"unsupported post_curl3D priority override"),
            ("waves23d-prio", sb_waves23d_sph_inv.replace('waves2_3D_fx_priority="0"', 'waves2_3D_fx_priority="-2"', 1),
             b"unsupported waves2_3D priority override"),
            ("ztranslate-prio", sb_explicit_off.replace('ztranslate_fx_priority="0"', 'ztranslate_fx_priority="2"', 1),
             b"unsupported ztranslate priority override"),
            ("spherical3dwf-prio", sb_explicit_off.replace('spherical3D_wf_fx_priority="0"', 'spherical3D_wf_fx_priority="2"', 1),
             b"unsupported spherical3D_wf priority override"),
            ("waves3wf-prio", sb_waves3_postcurl.replace('waves3_wf_fx_priority="0"', 'waves3_wf_fx_priority="2"', 1),
             b"unsupported waves3_wf priority override"),
            ("bad-shadow", sb_single_ztrans.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", sb_waves3_postcurl.replace('waves3_wf="0.65"', 'wfield_type="IMAGE_MAP" waves3_wf="0.65"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" post_curl3D_cz="0.5"', 1),
             b"post_curl3D parameters require a post_curl3D variation"),
            ("unknown-param", sb_waves23d_sph_inv.replace('waves2_3D="0.45"', 'waves2_3D="0.45" waves2_3D_bogus="1"', 1),
             b"unsupported xform attribute: waves2_3D_bogus"),
            ("non-canonical", sb_single_ztrans.replace('ztranslate="0.25"', "ztranslate='0.25'", 1),
             b"ztranslate requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-sb-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-sb-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"small-batch must reject unsupported {tag} before writing output")
        print("solid small-batch (ztranslate, pre_blur3D, waves2_3D, spherical3D_wf, waves3_wf, post_curl3D): "
              "Rust matches Java across 4 positive controls; 12 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_24():
        # subflame_wf (inline hex recursive sub-flames, CM_OFF / CM_DIRECT, scale/angle/offset/colorscale_z)
        # in shadow-free solids.
        sf_pal = "000000" * 256
        sf_leaf_xml = (
            '<flame name="sf-leaf" version="JWildfire 9.20" size="64 64" center="0 0" scale="20" '
            'preserve_z="1" oversample="1" filter="0.4" quality="1" background="0 0 0" '
            'brightness="4" gamma="4" gamma_threshold="0.01">\n'
            '  <xform weight="0.6" color="0.2" symmetry="0.2" opacity="0.7" linear3D="0.55" obj_mesh_wf="0.45" '
            'coefs="0.8 -0.2 0.2 0.8 0.1 -0.1" />\n'
            '  <xform weight="0.4" color="0.8" symmetry="-0.2" linear3D="0.7" spherical3D="0.3" '
            'coefs="0.6 0.1 -0.1 0.6 -0.15 0.15" />\n'
            '  <finalxform weight="0.0" color="0.9" symmetry="0.0" linear3D="0.85" coefs="1 0 0 1 0.05 -0.05" />\n'
            f'  <palette count="256" format="RGB">{sf_pal}</palette>\n'
            '</flame>'
        )
        sf_leaf_hex = sf_leaf_xml.encode("utf-8").hex().upper()
        sf_mid_xml = (
            '<flame name="sf-mid" version="JWildfire 9.20" size="64 64" center="0 0" scale="20" '
            'new_linear="1" oversample="1" filter="0.4" quality="1" background="0 0 0" '
            'brightness="4" gamma="4" gamma_threshold="0.01">\n'
            f'  <xform weight="0.7" color="0.3" symmetry="0.1" subflame_wf="1.0" subflame_wf_scale="0.75" '
            f'subflame_wf_angle="25.0" subflame_wf_offset_x="0.1" subflame_wf_offset_y="-0.15" '
            f'subflame_wf_offset_z="0.05" subflame_wf_colorscale_z="0.25" subflame_wf_color_mode="0" '
            f'subflame_wf_flame="{sf_leaf_hex}" coefs="1 0 0 1 0 0" />\n'
            '  <xform weight="0.3" color="0.7" symmetry="0.0" linear3D="0.65" coefs="0.7 0.1 -0.1 0.7 0.0 0.1" />\n'
            f'  <palette count="256" format="RGB">{sf_pal}</palette>\n'
            '</flame>'
        )
        sf_mid_hex = sf_mid_xml.encode("utf-8").hex().upper()
        sf_default_text = unscaled_text.replace(
            'linear3D="1"',
            f'subflame_wf="1.0" subflame_wf_flame="{sf_leaf_hex}"',
            1,
        )
        sf_explicit_off = explicit_off_text.replace(
            'linear3D="1"',
            f'subflame_wf="1.0" subflame_wf_fx_priority="0" subflame_wf_scale="1.0" subflame_wf_angle="0.0" '
            f'subflame_wf_offset_x="0.0" subflame_wf_offset_y="0.0" subflame_wf_offset_z="0.0" '
            f'subflame_wf_colorscale_z="0.0" subflame_wf_color_mode="-1" subflame_wf_flame_is_sequence="0" '
            f'subflame_wf_flame_sequence_start="1" subflame_wf_flame_sequence_end="0" '
            f'subflame_wf_flame_sequence_repeat="1" subflame_wf_flame_sequence_digits="4" '
            f'subflame_wf_flame="{sf_leaf_hex}" subflame_wf_flame_filename=""',
            1,
        )
        sf_direct_transform = unscaled_text.replace(
            'linear3D="1"',
            f'subflame_wf="2.0" subflame_wf_fx_priority="0" subflame_wf_scale="0.85" subflame_wf_angle="35.0" '
            f'subflame_wf_offset_x="0.2" subflame_wf_offset_y="-0.15" subflame_wf_offset_z="0.1" '
            f'subflame_wf_colorscale_z="0.45" subflame_wf_color_mode="0" subflame_wf_flame="{sf_leaf_hex}"',
            1,
        ).replace(
            "</flame>",
            f'  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="0.5" linear3D_fx_priority="0" '
            f'subflame_wf="1.0" subflame_wf_fx_priority="0" subflame_wf_scale="0.5" subflame_wf_color_mode="0" '
            f'subflame_wf_flame="{sf_leaf_hex}" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        sf_nested_text = unscaled_text.replace(
            'linear3D="1"',
            f'subflame_wf="1.0" subflame_wf_fx_priority="0" subflame_wf_scale="0.9" subflame_wf_angle="-20.0" '
            f'subflame_wf_color_mode="0" subflame_wf_flame="{sf_mid_hex}"',
            1,
        )
        if (sf_default_text == unscaled_text or sf_explicit_off == explicit_off_text
                or sf_direct_transform == unscaled_text or "<finalxform " not in sf_direct_transform
                or sf_nested_text == unscaled_text):
            raise oracle.OracleError("missing synthetic subflame_wf fixture anchor")
        sf_captures = {}
        for sf_tag, sf_xml in (
            ("sf-default", sf_default_text),
            ("sf-explicit-off", sf_explicit_off),
            ("sf-direct-transform", sf_direct_transform),
            ("sf-nested", sf_nested_text),
        ):
            src = work / f"solid-{sf_tag}.flame"
            src.write_text(sf_xml, encoding="utf-8")
            exp = run(f"{sf_tag}-a", src)
            if exp != run(f"{sf_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{sf_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{sf_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{sf_tag}: Rust solid raster or RGB differs from pinned Java")
            sf_captures[sf_tag] = exp
        if sf_captures["sf-default"] != sf_captures["sf-explicit-off"]:
            raise oracle.OracleError("subflame_wf omitted vs explicit OFF must match identically")
        for left, right, reason in (
            ("sf-default", "sf-direct-transform", "default CM_OFF vs transformed CM_DIRECT + final subflame"),
            ("sf-default", "sf-nested", "single-level vs depth-2 nested subflame"),
        ):
            if any(a == b for a, b in zip(sf_captures[left], sf_captures[right])):
                raise oracle.OracleError(f"subflame_wf {reason} must change raster and RGB")
        for tag, invalid, diagnostic in (
            ("missing-flame", unscaled_text.replace('linear3D="1"', 'subflame_wf="1.0"', 1),
             b"subflame_wf requires non-empty inline subflame_wf_flame XML"),
            ("empty-flame", sf_default_text.replace(f'subflame_wf_flame="{sf_leaf_hex}"', 'subflame_wf_flame=""', 1),
             b"subflame_wf requires non-empty inline subflame_wf_flame XML"),
            ("bad-flame-hex", sf_default_text.replace(f'subflame_wf_flame="{sf_leaf_hex}"', 'subflame_wf_flame="ABC"', 1),
             b"invalid subflame_wf_flame hex"),
            ("non-empty-filename", sf_explicit_off.replace('subflame_wf_flame_filename=""', 'subflame_wf_flame_filename="612E666C616D65"', 1),
             b"unsupported non-empty subflame_wf_flame_filename"),
            ("bad-filename-hex", sf_explicit_off.replace('subflame_wf_flame_filename=""', 'subflame_wf_flame_filename="F"', 1),
             b"invalid subflame_wf_flame_filename hex"),
            ("seq-mode", sf_explicit_off.replace('subflame_wf_flame_is_sequence="0"', 'subflame_wf_flame_is_sequence="1"', 1),
             b"unsupported subflame_wf_flame_is_sequence mode"),
            ("color-mode-nan", sf_explicit_off.replace('subflame_wf_color_mode="-1"', 'subflame_wf_color_mode="NaN"', 1),
             b"invalid subflame_wf_color_mode"),
            ("color-mode-inf", sf_explicit_off.replace('subflame_wf_color_mode="-1"', 'subflame_wf_color_mode="Infinity"', 1),
             b"invalid subflame_wf_color_mode"),
            ("bad-prio", sf_explicit_off.replace('subflame_wf_fx_priority="0"', 'subflame_wf_fx_priority="1"', 1),
             b"unsupported subflame_wf priority override"),
            ("bad-shadow", sf_default_text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("weighted", sf_default_text.replace('subflame_wf="1.0"', 'wfield_type="IMAGE_MAP" subflame_wf="1.0"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("non-canonical", sf_default_text.replace('subflame_wf="1.0"', "subflame_wf='1.0'", 1),
             b"subflame_wf requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-sf-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-sf-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"subflame_wf must reject unsupported {tag} before writing output")
        print("solid subflame_wf: Rust matches Java across 4 positive controls "
              "(default, explicit OFF, transformed CM_DIRECT+final, depth-2 nested); "
              "13 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_25():
        # mod_* color-effect no-op in solid renders + enforced post-priority overrides
        # (waves2, mobius, linear3D, blob3D, hypertile3D2, splits at fx_priority="1").
        mod_solid_text = unscaled_text.replace(
            'linear3D="1"',
            'mod_gamma="0.65" mod_gamma_speed="-0.3" mod_contrast="-0.4" mod_contrast_speed="0.2" '
            'mod_saturation="0.5" mod_saturation_speed="-0.25" mod_hue="0.3" mod_hue_speed="-0.15" linear3D="1"',
            1,
        )
        post_prio_a = unscaled_text.replace(
            'linear3D="1"',
            'linear3D="0.7" waves2="0.45" waves2_fx_priority="1" waves2_scalex="0.25" waves2_scaley="-0.2" '
            'waves2_freqx="2.2" waves2_freqy="1.8" mobius="0.35" mobius_fx_priority="1" '
            'mobius_re_a="1.1" mobius_im_a="-0.2" mobius_re_b="0.15" mobius_im_b="0.1" '
            'mobius_re_c="-0.1" mobius_im_c="0.2" mobius_re_d="0.9" mobius_im_d="-0.05"',
            1,
        )
        post_prio_b = explicit_off_text.replace(
            'linear3D="1"',
            'spherical3D="0.8" linear3D="0.4" linear3D_fx_priority="1" blob3D="0.35" blob3D_fx_priority="1" '
            'blob3D_low="0.2" blob3D_high="1.2" blob3D_waves="4.0" hypertile3D2="0.3" '
            'hypertile3D2_fx_priority="1" hypertile3D2_p="3" hypertile3D2_q="7" splits="0.25" '
            'splits_fx_priority="1" splits_x="0.2" splits_y="-0.15" splits_lshear="0.1" '
            'splits_rshear="-0.1" splits_ushear="0.08" splits_dshear="-0.08"',
            1,
        )
        if mod_solid_text == unscaled_text or post_prio_a == unscaled_text or post_prio_b == explicit_off_text:
            raise oracle.OracleError("missing synthetic mod_gamma/post-priority fixture anchor")
        for mp_tag, mp_xml, expect_same_as_baseline in (
            ("mod-effects", mod_solid_text, True),
            ("post-prio-a", post_prio_a, False),
            ("post-prio-b", post_prio_b, False),
        ):
            src = work / f"solid-{mp_tag}.flame"
            src.write_text(mp_xml, encoding="utf-8")
            exp = run(f"{mp_tag}-a", src)
            if exp != run(f"{mp_tag}-b", src):
                raise oracle.OracleError(f"{mp_tag}: must repeat across JVMs")
            if expect_same_as_baseline:
                if exp != native_off:
                    raise oracle.OracleError(f"{mp_tag}: solid render must ignore mod_* color effects")
            elif any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{mp_tag}: post-priority overrides must change raster and RGB")
            prefix = work / f"solid-{mp_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{mp_tag}: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("mod-bad-shadow", mod_solid_text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("mod-non-canonical", mod_solid_text.replace('mod_gamma="0.65"', "mod_gamma='0.65'", 1),
             b"mod_gamma requires canonical double-quoted attributes"),
            ("post-waves2-bad-shadow", post_prio_a.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("post-waves2-weighted", post_prio_a.replace('waves2="0.45"', 'wfield_type="IMAGE_MAP" waves2="0.45"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("post-waves2-non-canonical", post_prio_a.replace('waves2_fx_priority="1"', "waves2_fx_priority='1'", 1),
             b"post waves2 requires canonical double-quoted attributes"),
            ("post-waves2-bad-prio", post_prio_a.replace('waves2_fx_priority="1"', 'waves2_fx_priority="-2"', 1),
             b"unsupported waves2 priority override"),
            ("post-mobius-bad-prio", post_prio_a.replace('mobius_fx_priority="1"', 'mobius_fx_priority="2"', 1),
             b"unsupported mobius priority override"),
        ):
            source = work / f"solid-mp-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-mp-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"mod/post-prio must reject unsupported {tag} before writing output")
        print("solid mod_* + post-priority (waves2, mobius, linear3D, blob3D, hypertile3D2, splits): "
              "Rust matches Java across 3 positive controls; 7 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_26():
        # OFF-shadow active camera DOF (legacy + new BUBBLE/RECT/CLOVERLEAF/SINEBLUR + cam_dof_param1)
        # plus crackle and linear variations.
        off_dof_legacy = unscaled_text.replace(
            'sld_render_enabled="1"',
            'sld_render_enabled="1" cam_dof="0.12" cam_zpos="3.5" cam_dof_shape="BUBBLE"',
            1,
        )
        off_dof_rect_crackle = unscaled_text.replace(
            'sld_render_enabled="1"',
            'sld_render_enabled="1" cam_dof="0.22" new_dof="1" cam_dof_area="0.45" cam_dof_exponent="2.0" '
            'cam_dof_shape="RECT" cam_dof_param1="0.6" cam_dof_rotate="10.0" cam_dof_scale="2.5" cam_dof_fade="0.0"',
            1,
        ).replace(
            'linear3D="1"',
            'crackle="0.85" crackle_cellsize="0.45" crackle_power="0.25" crackle_distort="0.6" '
            'crackle_scale="1.0" crackle_z="0.15" linear="0.25"',
            1,
        )
        off_dof_clover_sine = explicit_off_text.replace(
            'sld_render_enabled="1"',
            'sld_render_enabled="1" cam_dof="0.18" new_dof="1" cam_dof_area="0.5" cam_dof_exponent="2.0" '
            'cam_dof_shape="SINEBLUR" cam_dof_param1="1.8" cam_xfocus="0.1" cam_yfocus="-0.05" cam_zfocus="0.05"',
            1,
        ).replace(
            'linear3D="1"',
            'crackle="0.5" crackle_cellsize="0.5" crackle_distort="0.4" linear="0.6"',
            1,
        )
        off_dof_clover = explicit_off_text.replace(
            'sld_render_enabled="1"',
            'sld_render_enabled="1" cam_dof="0.2" new_dof="1" cam_dof_area="0.4" cam_dof_exponent="2.0" '
            'cam_dof_shape="CLOVERLEAF"',
            1,
        )
        if (off_dof_legacy == unscaled_text or off_dof_rect_crackle == unscaled_text
                or off_dof_clover_sine == explicit_off_text or off_dof_clover == explicit_off_text):
            raise oracle.OracleError("missing synthetic OFF-DOF/crackle/linear fixture anchor")
        for dc_tag, dc_xml in (
            ("off-dof-legacy", off_dof_legacy),
            ("off-dof-rect-crackle", off_dof_rect_crackle),
            ("off-dof-sineblur-linear", off_dof_clover_sine),
            ("off-dof-cloverleaf", off_dof_clover),
        ):
            src = work / f"solid-{dc_tag}.flame"
            src.write_text(dc_xml, encoding="utf-8")
            exp = run(f"{dc_tag}-a", src)
            if exp != run(f"{dc_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{dc_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{dc_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{dc_tag}: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("bad-dof-shape", off_dof_clover.replace('cam_dof_shape="CLOVERLEAF"', 'cam_dof_shape="STARBLUR"', 1),
             b"unsupported cam_dof_shape"),
            ("param1-bubble", off_dof_legacy.replace('cam_dof_shape="BUBBLE"', 'cam_dof_shape="BUBBLE" cam_dof_param1="0.5"', 1),
             b"unsupported flame attribute: cam_dof_param1"),
            ("param1-cloverleaf", off_dof_clover.replace('cam_dof_shape="CLOVERLEAF"', 'cam_dof_shape="CLOVERLEAF" cam_dof_param1="0.5"', 1),
             b"unsupported flame attribute: cam_dof_param1"),
            ("rect-bad-shadow", off_dof_rect_crackle.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("dof-non-canonical", off_dof_clover.replace('cam_dof_shape="CLOVERLEAF"', "cam_dof_shape='CLOVERLEAF'", 1),
             b"solid DOF settings require canonical double-quoted attributes"),
            ("dof-out-of-range", off_dof_legacy.replace('cam_dof="0.12"', 'cam_dof="1.5"', 1),
             b"active camera depth of field requires cam_dof in (1e-8, 1.0]"),
            ("dof-epsilon-boundary", off_dof_legacy.replace('cam_dof="0.12"', 'cam_dof="1e-8"', 1),
             b"active camera depth of field requires cam_dof in (1e-8, 1.0]"),
            ("crackle-bad-shadow", unscaled_text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1).replace('linear3D="1"', 'crackle="0.8"', 1),
             b"unsupported solid shadow type"),
            ("crackle-weighted", off_dof_rect_crackle.replace('crackle="0.85"', 'wfield_type="IMAGE_MAP" crackle="0.85"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("crackle-bad-prio", off_dof_rect_crackle.replace('crackle="0.85"', 'crackle="0.85" crackle_fx_priority="2"', 1),
             b"unsupported crackle priority override"),
            ("linear-bad-prio", off_dof_rect_crackle.replace('linear="0.25"', 'linear="0.25" linear_fx_priority="2"', 1),
             b"unsupported linear priority override"),
        ):
            source = work / f"solid-dc-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-dc-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"OFF-DOF/crackle/linear must reject unsupported {tag} before writing output")
        print("solid OFF-DOF (legacy+BUBBLE/RECT/CLOVERLEAF/SINEBLUR) + crackle + linear: "
              "Rust matches Java across 4 positive controls; 11 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_27():
        # Long-tail shadow-free solid batch: bwrands (prio 0/1), juliascope, voron (prio 0/1),
        # dc_cube, split, hypertile3D1, bubble2, pre_wave3D_wf (pre & prio-1 noop), curl_sp, post_zscale_wf (prio 0/1).
        lt_bwrands_julia_voron = unscaled_text.replace(
            'linear3D="1"',
            'bwrands="0.65" bwrands_cellsize="0.8" bwrands_loonie_chance="0.35" bwrands_petals_chance="0.35" '
            'bwrands_inner_twist="0.2" bwrands_outer_twist="-0.15" '
            'juliascope="0.4" juliascope_power="3" juliascope_dist="1.1" '
            'voron="0.2" voron_fx_priority="1" voron_k="2.1" voron_step="0.45" voron_num="3" voron_xseed="5" voron_yseed="7"',
            1,
        ).replace(
            'xerf="0.2"',
            'xerf="0.2" voron="0.25" voron_fx_priority="0" voron_k="1.6" voron_step="0.4" voron_num="2"',
            1,
        )
        lt_cube_split_ht1_bubble2 = unscaled_text.replace(
            'linear3D="1"',
            'dc_cube="0.45" dc_cube_c1="0.1" dc_cube_c2="0.25" dc_cube_c3="0.4" dc_cube_c4="0.55" '
            'dc_cube_c5="0.7" dc_cube_c6="0.85" dc_cube_x="1.1" dc_cube_y="0.9" dc_cube_z="1.2" '
            'split="0.3" split_xsize="0.35" split_ysize="0.45" '
            'hypertile3D1="0.35" hypertile3D1_p="4" hypertile3D1_q="5" '
            'bubble2="-0.25" bubble2_x="1.1" bubble2_y="0.9" bubble2_z="0.3" '
            'bwrands="0.2" bwrands_fx_priority="1" bwrands_cellsize="1.2"',
            1,
        )
        lt_prewave_curlsp_zscale = explicit_off_text.replace(
            'linear3D="1"',
            'linear3D="0.55" pre_wave3D_wf="0.35" pre_wave3D_wf_fx_priority="-1" pre_wave3D_wf_axis="3" '
            'pre_wave3D_wf_wavelen="0.7" pre_wave3D_wf_phase="0.2" pre_wave3D_wf_damping="0.04" '
            'curl_sp="0.45" curl_sp_pow="0.92" curl_sp_c1="-0.02" curl_sp_c2="0.04" curl_sp_sx="0.08" curl_sp_sy="-0.05" curl_sp_dc="0.3" '
            'post_zscale_wf="0.85" post_zscale_wf_fx_priority="0" post_zscale_wf_ztranslate="0.15"',
            1,
        ).replace(
            'xerf="0.2"',
            'xerf="0.2" pre_wave3D_wf="0.6" pre_wave3D_wf_fx_priority="1" '
            'post_zscale_wf="0.9" post_zscale_wf_fx_priority="1" post_zscale_wf_ztranslate="-0.1"',
            1,
        ).replace(
            '</flame>',
            '  <finalxform weight="0.0" color="0.0" symmetry="0.0" linear3D="1.0" '
            'post_zscale_wf="0.95" post_zscale_wf_fx_priority="1" post_zscale_wf_ztranslate="0.05" coefs="1 0 0 1 0 0" />\n</flame>',
            1,
        )
        if (lt_bwrands_julia_voron == unscaled_text or lt_cube_split_ht1_bubble2 == unscaled_text
                or lt_prewave_curlsp_zscale == explicit_off_text):
            raise oracle.OracleError("missing synthetic long-tail solid batch fixture anchor")
        for lt_tag, lt_xml in (
            ("lt-bwrands-julia-voron", lt_bwrands_julia_voron),
            ("lt-cube-split-ht1-bubble2", lt_cube_split_ht1_bubble2),
            ("lt-prewave-curlsp-zscale", lt_prewave_curlsp_zscale),
        ):
            src = work / f"solid-{lt_tag}.flame"
            src.write_text(lt_xml, encoding="utf-8")
            exp = run(f"{lt_tag}-a", src)
            if exp != run(f"{lt_tag}-b", src) or any(a == b for a, b in zip(exp, native_off)):
                raise oracle.OracleError(f"{lt_tag}: must repeat across JVMs and differ from baseline in raster and RGB")
            prefix = work / f"solid-{lt_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{lt_tag}: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("julia-no-power", unscaled_text.replace('linear3D="1"', 'juliascope="0.5"', 1),
             b"missing juliascope_power"),
            ("julia-zero-power", unscaled_text.replace('linear3D="1"', 'juliascope="0.5" juliascope_power="0"', 1),
             b"juliascope_power must round to a nonzero power"),
            ("prewave-prio0", unscaled_text.replace('linear3D="1"', 'linear3D="0.5" pre_wave3D_wf="0.5" pre_wave3D_wf_fx_priority="0"', 1),
             b"unsupported pre_wave3D_wf priority override"),
            ("bwrands-bad-shadow", unscaled_text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1).replace('linear3D="1"', 'bwrands="0.65"', 1),
             b"unsupported solid shadow type"),
            ("voron-weighted", lt_bwrands_julia_voron.replace('voron="0.2"', 'wfield_type="IMAGE_MAP" voron="0.2"', 1),
             b"unsupported weighting field type: IMAGE_MAP"),
            ("dccube-non-canonical", lt_cube_split_ht1_bubble2.replace('dc_cube="0.45"', "dc_cube='0.45'", 1),
             b"dc_cube requires canonical double-quoted attributes"),
            ("split-bad-prio", lt_cube_split_ht1_bubble2.replace('split="0.3"', 'split="0.3" split_fx_priority="2"', 1),
             b"unsupported split priority override"),
            ("ht1-bad-prio", lt_cube_split_ht1_bubble2.replace('hypertile3D1="0.35"', 'hypertile3D1="0.35" hypertile3D1_fx_priority="2"', 1),
             b"unsupported hypertile3D1 priority override"),
            ("bubble2-bad-prio", lt_cube_split_ht1_bubble2.replace('bubble2="-0.25"', 'bubble2="-0.25" bubble2_fx_priority="2"', 1),
             b"unsupported bubble2 priority override"),
            ("curlsp-orphan", unscaled_text.replace('linear3D="1"', 'linear3D="1" curl_sp_pow="1.2"', 1),
             b"curl_sp parameters require a curl_sp variation"),
            ("zscale-bad-prio", unscaled_text.replace('linear3D="1"', 'linear3D="0.5" post_zscale_wf="0.5" post_zscale_wf_fx_priority="-2"', 1),
             b"unsupported post_zscale_wf priority override"),
        ):
            source = work / f"solid-lt-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-lt-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"long-tail solid batch must reject unsupported {tag} before writing output")
        print("solid long-tail batch (bwrands, juliascope, voron, dc_cube, split, hypertile3D1, bubble2, pre_wave3D_wf, curl_sp, post_zscale_wf): "
              "Rust matches Java across 3 positive controls; 12 invalid/non-canonical controls rejected", flush=True)

    def _solid_sec_28():
        # FAST shadow generalization: multi-light (1-light, 2-casting, 0-casting), omitted light angles,
        # scaled shadowmap_size, 3+ materials, oversample=3 MITCHELL, non-COSA light_diff_func,
        # FAST active DOF (RECT+param1 & legacy), mod_*, post-priority, and #222 solid variations.
        fast_gen_multi = text.replace(
            'oversample="1" filter="1.0"',
            'oversample="3" filter="1.0" filter_kernel="MITCHELL" '
            'sld_render_material_count="1" sld_render_material_light_diif_func0="COSA_SQUARE"',
            1,
        ).replace(
            'linear3D="1"',
            'hypertile3D2="0.6" mod_gamma="0.5" waves2="0.25" waves2_fx_priority="1" waves2_scalex="0.2" waves2_scaley="-0.15"',
            1,
        )
        fast_gen_two_cast = text.replace(
            'size="160 120" center="0 0" scale="50"',
            'size="1920 1080" center="0 0" scale="500"',
            1,
        ).replace(
            'sld_render_shadowmap_size="256"',
            'sld_render_shadowmap_size="5120"',
            1,
        ).replace(
            'sld_render_light_altitude1="55" sld_render_light_azimuth1="-15" sld_render_light_shadows1="0"',
            'sld_render_light_shadows1="1"',
            1,
        )
        fast_gen_one_light_dof = text.replace(
            'sld_render_ligtht_count="2"',
            'sld_render_ligtht_count="1" cam_dof="0.12" new_dof="1" cam_dof_area="0.45" cam_dof_exponent="2.0" '
            'cam_dof_shape="RECT" cam_dof_param1="0.6"',
            1,
        ).replace(
            ' sld_render_light_altitude1="55" sld_render_light_azimuth1="-15" sld_render_light_shadows1="0"',
            '',
            1,
        ).replace(
            'linear3D="1"',
            'crackle="0.6" crackle_cellsize="0.5" crackle_distort="0.4" bwrands="0.4" bwrands_cellsize="1.0"',
            1,
        )
        fast_gen_zero_cast_legacy = text.replace(
            'sld_render_light_shadows0="1"',
            'sld_render_light_shadows0="0" cam_dof="0.12" cam_zpos="3.5" '
            'sld_render_material_count="2" sld_render_material_diffuse0="0.8" sld_render_material_light_diif_func0="COSA_HALVE"',
            1,
        )
        if (fast_gen_multi == text or fast_gen_two_cast == text
                or fast_gen_one_light_dof == text or fast_gen_zero_cast_legacy == text):
            raise oracle.OracleError("missing synthetic FAST generalization fixture anchor")
        for fg_tag, fg_xml, fg_dims, fg_lights in (
            ("fast-gen-multi", fast_gen_multi, (490, 370), 2),
            ("fast-gen-two-cast", fast_gen_two_cast, (164, 124), 2),
            ("fast-gen-one-light-dof", fast_gen_one_light_dof, (164, 124), 1),
            ("fast-gen-zero-cast-legacy", fast_gen_zero_cast_legacy, (164, 124), 2),
        ):
            src = work / f"solid-{fg_tag}.flame"
            src.write_text(fg_xml, encoding="utf-8")
            exp = run(f"{fg_tag}-a", src, expected_dims=fg_dims, expected_lights=fg_lights)
            if exp != run(f"{fg_tag}-b", src, expected_dims=fg_dims, expected_lights=fg_lights) or any(a == b for a, b in zip(exp, (raster, rgb))):
                raise oracle.OracleError(f"{fg_tag}: must repeat across JVMs and differ from FAST baseline in raster and RGB")
            prefix = work / f"solid-{fg_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{fg_tag}: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("bogus", text.replace('sld_render_shadow_type="FAST"', 'sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type: BOGUS"),
            ("light-count-cap", text.replace('sld_render_ligtht_count="2"', 'sld_render_ligtht_count="17"', 1),
             b"unsupported sld_render_ligtht_count"),
            ("mat-count-zero", text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_material_count="0"', 1),
             b"unsupported material count"),
            ("mat-count-cap", text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_material_count="17"', 1),
             b"unsupported material count"),
            ("leading-zero-light", text.replace('sld_render_light_altitude0="34"', 'sld_render_light_altitude00="34"', 1),
             b"unsupported flame attribute"),
            ("entity-count", text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" sld_render_material_count="&#49;"', 1),
             b"non-canonical entity"),
            ("orphan-light", text.replace('sld_render_ligtht_count="2"', 'sld_render_ligtht_count="1"', 1),
             b"orphan light attribute exceeds sld_render_ligtht_count"),
            ("omitted-light-count", text.replace(' sld_render_ligtht_count="2"', '', 1),
             b"orphan light attribute requires sld_render_ligtht_count"),
            ("shadowmap-zero", text.replace('sld_render_shadowmap_size="256"', 'sld_render_shadowmap_size="0"', 1),
             b"unsupported sld_render_shadowmap_size"),
            ("shadowmap-huge", text.replace('sld_render_shadowmap_size="256"', 'sld_render_shadowmap_size="4096"', 1),
             b"unsupported effective shadowmap size"),
            ("bad-cast-flag", text.replace('sld_render_light_shadows0="1"', 'sld_render_light_shadows0="2"', 1),
             b"invalid cast-shadow flag"),
            ("bad-dof", text.replace('sld_render_enabled="1"', 'sld_render_enabled="1" cam_dof="1.5"', 1),
             b"active camera depth of field requires cam_dof in (1e-8, 1.0]"),
        ):
            source = work / f"solid-fg-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-fg-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"FAST generalization must reject unsupported {tag} before writing output")
        print("solid FAST generalization (multi-light, scaled shadowmap, oversample=3 MITCHELL, non-COSA, FAST DOF, #222 variations): "
              "Rust matches Java across 4 positive controls; 12 invalid controls rejected", flush=True)

    def _solid_sec_29():
        smooth_r2 = text.replace(
            'sld_render_shadow_type="FAST"',
            'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="2.0"',
            1,
        )
        smooth_os2 = text.replace(
            'sld_render_shadow_type="FAST"',
            'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="1.5"',
            1,
        ).replace(
            'oversample="1" filter="1.0"',
            'oversample="2" filter="1.0" filter_kernel="MITCHELL"',
            1,
        )
        smooth_zero = text.replace(
            'sld_render_shadow_type="FAST"',
            'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="0"',
            1,
        )
        smooth_two_casters = text.replace(
            'sld_render_shadow_type="FAST"',
            'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="8.0"',
            1,
        ).replace('sld_render_light_shadows1="0"', 'sld_render_light_shadows1="1"', 1)
        smooth_zero_caster = smooth_r2.replace('sld_render_light_shadows0="1"', 'sld_render_light_shadows0="0"', 1)
        if (smooth_r2 == text or smooth_os2 == text or smooth_zero == text
                or smooth_two_casters == text or smooth_zero_caster == smooth_r2):
            raise oracle.OracleError("missing synthetic SMOOTH shadow fixture anchor")
        smooth_captured = {}
        for sm_tag, sm_xml, sm_dims in (
            ("smooth-r2", smooth_r2, (164, 124)),
            ("smooth-os2-mitchell", smooth_os2, (326, 246)),
            ("smooth-zero", smooth_zero, (164, 124)),
            ("smooth-two-casters-strided", smooth_two_casters, (164, 124)),
            ("smooth-zero-caster", smooth_zero_caster, (164, 124)),
        ):
            src = work / f"solid-{sm_tag}.flame"
            src.write_text(sm_xml, encoding="utf-8")
            exp = run(f"{sm_tag}-a", src, expected_dims=sm_dims, expected_lights=2)
            if exp != run(f"{sm_tag}-b", src, expected_dims=sm_dims, expected_lights=2):
                raise oracle.OracleError(f"{sm_tag}: did not repeat across JVMs")
            prefix = work / f"solid-{sm_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{sm_tag}: Rust solid raster or RGB differs from pinned Java")
            smooth_captured[sm_tag] = exp
        if any(a == b for a, b in zip(smooth_captured["smooth-r2"], (raster, rgb))):
            raise oracle.OracleError("smooth-r2 must differ from FAST baseline in both raster and RGB")
        if any(a == b for a, b in zip(smooth_captured["smooth-r2"], native_off)):
            raise oracle.OracleError("smooth-r2 must differ from OFF baseline in both raster and RGB")
        if any(a == b for a, b in zip(smooth_captured["smooth-two-casters-strided"], smooth_captured["smooth-r2"])):
            raise oracle.OracleError("smooth-two-casters-strided must differ from single-caster smooth-r2 in both raster and RGB")
        if smooth_captured["smooth-zero"] != (raster, rgb):
            raise oracle.OracleError("smooth-zero must match FAST baseline in both raster and RGB")
        if smooth_captured["smooth-zero-caster"] != native_off:
            raise oracle.OracleError("smooth-zero-caster must match OFF baseline in both raster and RGB")
        for tag, invalid, diagnostic in (
            ("neg-radius", text.replace('sld_render_shadow_type="FAST"',
                                        'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="-0.1"', 1),
             b"unsupported negative sld_render_shadow_smooth_radius"),
            ("nan-radius", text.replace('sld_render_shadow_type="FAST"',
                                        'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="NaN"', 1),
             b"missing or nonfinite sld_render_shadow_smooth_radius"),
            ("entity-radius", text.replace('sld_render_shadow_type="FAST"',
                                           'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="&#49;"', 1),
             b"non-canonical entity"),
            ("single-quote-radius", text.replace('sld_render_shadow_type="FAST"',
                                                 "sld_render_shadow_type=\"SMOOTH\" sld_render_shadow_smooth_radius='2.0'", 1),
             b"non-canonical entity"),
            ("spaced-radius", text.replace('sld_render_shadow_type="FAST"',
                                           'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius = "2.0"', 1),
             b"non-canonical entity"),
        ):
            source = work / f"solid-sm-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-sm-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"SMOOTH shadows must reject unsupported {tag} before writing output")
        print("solid SMOOTH shadows (r=2.0, oversample=2 MITCHELL, r=0 FAST fallback, 2-caster strided, 0-caster OFF): "
              "Rust matches Java across 5 positive controls; 5 invalid controls rejected", flush=True)
        s3d_carpet_mobiq = text.replace(
            'linear3D="1"',
            'dc_carpet3D="0.55" dc_carpet3D_origin="0.7" dc_carpet3D_scale_z="0.4" dc_carpet3D_sides="1" '
            'mobiq="0.45" mobiq_qat="1.1" mobiq_qax="0.2" mobiq_qay="-0.3" mobiq_qdt="0.9"',
            1,
        )
        s3d_mobius3d_sq = smooth_r2.replace(
            'linear3D="1"',
            'mobius3D_with_inverse="0.55" mobius3D_with_inverse_a_re="1.8" mobius3D_with_inverse_b_im="-0.9" '
            'mobius3D_with_inverse_c_im="-0.8" mobius3D_with_inverse_d_re="0.4" mobius3D_with_inverse_normalize="1" '
            'square3D="0.45"',
            1,
        )
        s3d_mobiusn_post = text.replace(
            'linear3D="1"',
            'mobiusN="0.6" mobiusN_power="2.4" mobiusN_dist="1.25" '
            'linear3D="0.4" linear3D_fx_priority="1"',
            1,
        ).replace(
            'xerf="0.2"',
            'xerf="0.2" mobiusN="0.35" mobiusN_fx_priority="1" mobiusN_power="2.0" mobiusN_dist="1.1"',
            1,
        )
        s3d_truchet = unscaled_text.replace(
            'linear3D="1"',
            'truchet_ae="0.7" truchet_ae_seed="7" truchet_ae_step="0.45" truchet_ae_width="0.3" '
            'truchet_ae_angle="0.25" truchet_ae_layout="2" truchet_ae_style="3"',
            1,
        ).replace(
            'xerf="0.2"',
            'xerf="0.2" truchet_ae="0.3" truchet_ae_step="0.8" truchet_ae_seed="67"',
            1,
        )
        if (s3d_carpet_mobiq == text or s3d_mobius3d_sq == smooth_r2
                or 'mobiusN_fx_priority="1"' not in s3d_mobiusn_post
                or 'truchet_ae_seed="67"' not in s3d_truchet):
            raise oracle.OracleError("missing synthetic shadowed 3D variation fixture anchor")
        for s3d_tag, s3d_xml, s3d_baseline in (
            ("s3d-carpet-mobiq", s3d_carpet_mobiq, (raster, rgb)),
            ("s3d-mobius3d-sq", s3d_mobius3d_sq, smooth_captured["smooth-r2"]),
            ("s3d-mobiusn-post", s3d_mobiusn_post, (raster, rgb)),
            ("s3d-truchet", s3d_truchet, native_off),
        ):
            src = work / f"solid-{s3d_tag}.flame"
            src.write_text(s3d_xml, encoding="utf-8")
            exp = run(f"{s3d_tag}-a", src, expected_dims=(164, 124), expected_lights=2)
            if exp != run(f"{s3d_tag}-b", src, expected_dims=(164, 124), expected_lights=2):
                raise oracle.OracleError(f"{s3d_tag}: did not repeat across JVMs")
            if any(a == b for a, b in zip(exp, s3d_baseline)):
                raise oracle.OracleError(f"{s3d_tag}: must differ from baseline in both raster and RGB")
            prefix = work / f"solid-{s3d_tag}-rust"
            rust_capture(src, prefix, check=True)
            if tuple(prefix.with_suffix(ext).read_bytes() for ext in (".solid", ".rgb")) != exp:
                raise oracle.OracleError(f"{s3d_tag}: Rust solid raster or RGB differs from pinned Java")
        for tag, invalid, diagnostic in (
            ("carpet-prio", text.replace('linear3D="1"', 'dc_carpet3D="0.5" dc_carpet3D_fx_priority="2"', 1),
             b"unsupported dc_carpet3D priority override"),
            ("mobiq-prio", text.replace('linear3D="1"', 'mobiq="0.5" mobiq_fx_priority="2"', 1),
             b"unsupported mobiq priority override"),
            ("m3d-prio", text.replace('linear3D="1"', 'mobius3D_with_inverse="0.5" mobius3D_with_inverse_fx_priority="2"', 1),
             b"unsupported mobius3D_with_inverse priority override"),
            ("mobiusn-pre", text.replace('linear3D="1"', 'mobiusN="0.5" mobiusN_fx_priority="-2"', 1),
             b"unsupported mobiusN priority override"),
            ("square3d-prio", text.replace('linear3D="1"', 'square3D="0.5" square3D_fx_priority="2"', 1),
             b"unsupported square3D priority override"),
            ("truchet-prio", text.replace('linear3D="1"', 'truchet_ae="0.5" truchet_ae_fx_priority="2"', 1),
             b"unsupported truchet_ae priority override"),
            ("carpet-orphan", text.replace('linear3D="1"', 'linear3D="1" dc_carpet3D_origin="0.5"', 1),
             b"dc_carpet3D parameters require a dc_carpet3D variation"),
            ("square3d-quote", text.replace('linear3D="1"', "square3D='0.5'", 1),
             b"square3D requires canonical double-quoted attributes"),
        ):
            source = work / f"solid-s3d-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"solid-s3d-bad-{tag}-rust"
            refusal = rust_capture(source, rejected, capture_output=True)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"shadowed 3D cluster must reject unsupported {tag} before writing output")
        print("solid 3D cluster (dc_carpet3D, mobiq, mobius3D_with_inverse, mobiusN/post, square3D, truchet_ae): "
              "Rust matches Java across 4 positive controls (OFF/FAST/SMOOTH); 8 invalid controls rejected", flush=True)

    _solid_sections = [
        _solid_sec_0,
        _solid_sec_1,
        _solid_sec_2,
        _solid_sec_3,
        _solid_sec_4,
        _solid_sec_5,
        _solid_sec_6,
        _solid_sec_7,
        _solid_sec_8,
        _solid_sec_9,
        _solid_sec_10,
        _solid_sec_11,
        _solid_sec_12,
        _solid_sec_13,
        _solid_sec_14,
        _solid_sec_15,
        _solid_sec_16,
        _solid_sec_17,
        _solid_sec_18,
        _solid_sec_19,
        _solid_sec_20,
        _solid_sec_21,
        _solid_sec_22,
        _solid_sec_23,
        _solid_sec_24,
        _solid_sec_25,
        _solid_sec_26,
        _solid_sec_27,
        _solid_sec_28,
        _solid_sec_29,
    ]
    _run_pool([(i, fn) for i, fn in enumerate(_solid_sections)], workers, on_abort=probe_pool.close)
    trace_cp, trace_provenance = compile_trace_raster(export, jdk, work, runtime_cp)
    batch_traces = []
    for tag in ("a", "b"):
        prefix = work / f"solid-batches-{tag}"
        home = prefix.with_suffix(".home")
        home.mkdir()
        batch = prefix.with_suffix(".batches")
        subprocess.run([
            java, "-Djava.awt.headless=true", f"-Duser.home={home}", f"-Drwildfire.solid.trace={batch}",
            "-cp", trace_cp, "WholeRenderProbe", str(scene), str(prefix), str(WIDTH), str(HEIGHT),
            str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid",
        ], cwd=oracle.ROOT, check=True, timeout=120)
        if prefix.with_suffix(".solid").read_bytes() != raster or prefix.with_suffix(".rgb").read_bytes() != rgb:
            raise oracle.OracleError(f"{tag}: adding batch hooks changed native raster or RGB")
        batch_traces.append(batch)
    if batch_traces[0].read_bytes() != batch_traces[1].read_bytes():
        raise oracle.OracleError("solid batch traces differ across fresh JVMs")
    batch_source = batch_traces[0]
    if platform.system() == "Linux" and platform.machine() == "x86_64":
        batch_source = work / "solid-generated-rust.batches"
        direct_raster = work / "solid-direct-rust.solid"
        direct_rgb = work / "solid-direct-rust.rgb"
        _run_pool([
            ("batches", lambda: _run_cmd(
                [str(direct_bin), str(scene), "-", str(batch_source)],
                cwd=oracle.ROOT, check=True, timeout=120)),
            ("render", lambda: _run_cmd(
                [str(direct_bin), str(scene), "--render", str(direct_raster), str(direct_rgb)],
                cwd=oracle.ROOT, check=True, timeout=120)),
        ], min(2, workers))
        if batch_source.read_bytes() != batch_traces[0].read_bytes():
            raise oracle.OracleError("independently generated Rust batches differ from Java")
        trace_provenance["rust_batch_sha256"] = oracle.sha256_file(batch_source)
        if direct_raster.read_bytes() != raster or direct_rgb.read_bytes() != rgb:
            raise oracle.OracleError("typed direct solid render differs from native raster or decoded RGB")
        trace_provenance["rust_direct_raster_sha256"] = oracle.sha256_file(direct_raster)
        trace_provenance["rust_direct_rgb_sha256"] = oracle.sha256_file(direct_rgb)
    rust_raster = work / "solid-batches-rust.solid"
    subprocess.run([str(batches_bin), str(batch_source), str(rust_raster)],
                   cwd=oracle.ROOT, check=True, timeout=120)
    candidate = rust_raster.read_bytes()
    if candidate != raster:
        if len(candidate) != len(raster) or candidate[:12] != raster[:12]:
            raise oracle.OracleError("Rust solid batch replay produced a different raster layout")
        first = next(i for i, (a, b) in enumerate(zip(candidate, raster, strict=True)) if a != b)
        y, x = divmod((first - 12) // bindings.size, 164)
        raise oracle.OracleError(f"Rust solid batch replay differs at ({x}, {y}), raster byte {first}")
    print("solid-waves22: Rust batch replay matches the native raster byte-for-byte", flush=True)
    trace_provenance["trace_sha256"] = [oracle.sha256_file(p) for p in batch_traces]
    trace_provenance["rust_raster_sha256"] = oracle.sha256_file(rust_raster)
    probe = oracle.ROOT / "oracle/SolidShadingProbe.java"
    shade_classes = work / "solid-shading-classes"
    shade_classes.mkdir()
    subprocess.run([jdk["javac"], "-proc:none", "-cp", runtime_cp, "-d", str(shade_classes), str(probe)],
                   cwd=oracle.ROOT, check=True, timeout=120)
    shade_cp = os.pathsep.join((str(shade_classes), runtime_cp))
    shading = {"probe_sha256": oracle.sha256_file(probe), "trace_sha256": {}}
    shading_variants = (
        ("fixture", scene, rust_raster),
        ("edges", scene, rust_raster),
        ("no-ao", work / "solid-no-ao.flame", work / "solid-no-ao.solid"),
        ("no-shadows", work / "solid-no-shadows.flame", work / "solid-no-shadows.solid"),
    )

    def _run_shading_variant(variant, flame, source):
        traces = []
        for tag in ("a", "b"):
            trace = work / f"solid-shading-{variant}-{tag}.bin"
            home = trace.with_suffix(".home")
            home.mkdir()
            _run_cmd([java, "-Djava.awt.headless=true", f"-Duser.home={home}", "-cp", shade_cp,
                      "SolidShadingProbe", str(flame), str(source), str(trace),
                      *(["--edges"] if variant == "edges" else [])],
                     cwd=oracle.ROOT, check=True, timeout=120)
            traces.append(trace)
        if traces[0].read_bytes() != traces[1].read_bytes():
            raise oracle.OracleError(f"{variant}: solid shading differs across JVMs")
        _run_cmd([str(shading_bin), str(traces[0])],
                 cwd=oracle.ROOT, check=True, timeout=120)
        return [oracle.sha256_file(p) for p in traces]

    shading_results = _run_pool(
        [(variant, lambda v=variant, f=flame, s=source: _run_shading_variant(v, f, s))
         for variant, flame, source in shading_variants],
        workers,
    )
    for variant, _, _ in shading_variants:
        shading["trace_sha256"][variant] = shading_results[variant]
    gaussian = work / "solid-gaussian.flame"
    gaussian.write_text(text.replace('oversample="1" filter="1.0"',
                                     'oversample="2" filter="0.5" filter_kernel="GAUSSIAN"'), encoding="utf-8")
    if gaussian.read_text(encoding="utf-8") == text:
        raise oracle.OracleError("expected solid Gaussian fixture settings")
    dof = work / "solid-post-dof.flame"
    dof.write_text(gaussian.read_text(encoding="utf-8").replace(
        "<flame ", '<flame cam_dof="0.35" new_dof="1" cam_dof_exponent="2.0" post_bokeh_filter_kernel="SINEPOW15" '
        'post_bokeh_intensity="0.005" post_bokeh_brightness="1.0" '
        'post_bokeh_size="2.0" post_bokeh_activation="0.2" ', 1), encoding="utf-8")
    attractor = work / "solid-attractor.flame"
    attrs = (oracle.ROOT / "fixtures/solid-attractor-attributes.txt").read_text(encoding="utf-8").splitlines()
    if text.count(' linear3D="1"') != 1:
        raise oracle.OracleError("expected one linear transform for attractor substitution")
    attractor.write_text(text.replace(' linear3D="1"', ' ' + ' '.join(attrs) + ' dc_perlin="0.0"', 1).replace(
        "<flame ", '<flame cam_dof="0.0892" new_dof="1" cam_dof_area="0.5" cam_dof_exponent="2.0" ', 1),
        encoding="utf-8")
    # These controls use native rasters.
    pixel_variants = (
        ("fixture", scene, rust_raster, rgb),
        ("gaussian", gaussian, None, None),
        ("post-dof", dof, None, None),
        ("attractor", attractor, None, None),
    )

    def _run_pixel_variant(variant, flame, source, expected):
        captures = []
        for tag in ("a", "b"):
            prefix = work / f"solid-pixels-{variant}-{tag}"
            home = prefix.with_suffix(".home")
            home.mkdir()
            java_cmd = [java, "-Djava.awt.headless=true", f"-Duser.home={home}", "-cp", shade_cp]
            raster_path = source if source is not None else prefix.with_suffix(".solid")
            if source is None:
                probe_pool.run([str(flame), str(prefix), str(WIDTH), str(HEIGHT),
                                str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--solid"],
                               slot=tag)
            settings = prefix.with_suffix(".settings")
            _run_cmd(java_cmd + ["SolidShadingProbe", str(flame), str(raster_path), str(settings), "--pixels"],
                     cwd=oracle.ROOT, check=True, timeout=120)
            captures.append((settings.read_bytes(), raster_path.read_bytes(),
                             expected if expected is not None else prefix.with_suffix(".rgb").read_bytes()))
        if captures[0] != captures[1]:
            raise oracle.OracleError(f"{variant}: solid settings, raster or decoded RGB differs across JVMs")
        stem = work / f"solid-pixels-{variant}-a"
        output = work / f"solid-pixels-{variant}-rust.rgb"
        _run_cmd([str(replay_bin),
                  str(stem.with_suffix(".settings")), str(source or stem.with_suffix(".solid")), str(output)],
                 cwd=oracle.ROOT, check=True, timeout=120)
        if output.read_bytes() != captures[0][2]:
            raise oracle.OracleError(f"{variant}: Rust solid pixel replay differs from decoded Java RGB")
        if variant in ("fixture", "gaussian"):
            xml_output = work / f"solid-pixels-{variant}-xml.rgb"
            _run_cmd([str(replay_bin),
                      "--flame", str(flame), str(source or stem.with_suffix(".solid")), str(xml_output)],
                     cwd=oracle.ROOT, check=True, timeout=120)
            if xml_output.read_bytes() != captures[0][2]:
                raise oracle.OracleError(f"{variant}: XML-configured solid pixels differ from decoded Java RGB")
        if variant in ("post-dof", "attractor") and platform.system() == "Linux" and platform.machine() == "x86_64":
            direct_raster = work / f"solid-{variant}-direct.solid"
            direct_rgb = work / f"solid-{variant}-direct.rgb"
            _run_cmd([str(direct_bin), str(flame), "--render",
                      str(direct_raster), str(direct_rgb)], cwd=oracle.ROOT, check=True, timeout=120)
            if (direct_raster.read_bytes(), direct_rgb.read_bytes()) != captures[0][1:]:
                raise oracle.OracleError(f"{variant}: direct solid render differs from native raster or decoded RGB")
        print(f"solid-waves22 {variant}: Rust pixel replay matches decoded Java RGB byte-for-byte", flush=True)
        return (
            {"settings_sha256": oracle.sha256_file(stem.with_suffix(".settings")),
             "rgb_sha256": oracle.sha256_file(output)},
            captures[0][2],
        )

    pixel_results = _run_pool(
        [(variant, lambda v=variant, f=flame, s=source, e=expected: _run_pixel_variant(v, f, s, e))
         for variant, flame, source, expected in pixel_variants],
        workers,
        on_abort=probe_pool.close,
    )
    if pixel_results["post-dof"][1] == pixel_results["gaussian"][1]:
        raise oracle.OracleError("post-DOF control did not change decoded RGB")
    pixel_proof = {variant: pixel_results[variant][0] for variant, _, _, _ in pixel_variants}
    return {"status": "rust_pixel_replay", "runs": dict(sorted(results.items())), "batches": trace_provenance, "shading": shading,
            "pixels": pixel_proof}


def check_document_interop(jdk, runtime_cp, work):
    report = {}
    for name in ("translation-only", "solid-waves22"):
        home = work / f"document-{name}.home"
        home.mkdir()
        original, edited, undone = [work / f"{name}-{kind}.flame" for kind in ("java", "rust", "undo")]
        java = [jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={home}",
                "-cp", runtime_cp, "DocumentInteropProbe"]
        fixture = oracle.ROOT / "fixtures" / f"{name}.flame"
        subprocess.run([*java, "write", str(fixture), str(original)], check=True, timeout=60)
        subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-flame-document", "--example",
                        "check_document_interop", "--", str(original), str(edited), str(undone)],
                       cwd=oracle.ROOT, check=True, timeout=120)
        subprocess.run([*java, "verify", str(original), str(edited), str(undone)], check=True, timeout=60)
        mutant = subprocess.run([*java, "verify", str(original), str(original), str(undone)],
                                capture_output=True, timeout=60)
        if mutant.returncode != 1 or b"unexpected edited or undone coordinates" not in mutant.stderr:
            raise oracle.OracleError(f"document interop negative control did not detect omitted edit: {name}")
        report[name] = {"edited_sha256": oracle.sha256_file(edited), "undo_byte_exact": True}
    return report


def check_cpu_no_denoising(probe_pool, work, capture_bin, workers):
    # The reference without an OPTiX request must match both explicit CPU
    # captures of the same public scene with the request present in its XML.
    # Baseline runs in a fresh single-shot JVM while explicit/repeat run on
    # paired server slots ('a'/'b'), proving server-mode equivalence on every run.
    source = oracle.ROOT / "fixtures" / "translation-only.flame"
    xml = source.read_text(encoding="utf-8")
    if "ai_post_denoiser=" in xml or "<flame " not in xml:
        raise oracle.OracleError("unexpected CPU no-denoising witness metadata")
    active = work / "explicit-optix.flame"
    active.write_text(xml.replace("<flame ", '<flame ai_post_denoiser="OPTIX" ', 1), encoding="utf-8")
    args = list(map(str, (WIDTH, HEIGHT, QUALITY, SEED, AA_AMOUNT, AA_RADIUS)))
    baseline_mode = "--corpus" if platform.system() == "Linux" else "--cpu-no-denoising"
    probe_pool.run_single([str(source), str(work / "cpu-java-baseline"), *args, baseline_mode], timeout=60)
    probe_pool.run([str(active), str(work / "cpu-java-explicit"), *args, "--cpu-no-denoising"], slot="a", timeout=60)
    probe_pool.run([str(active), str(work / "cpu-java-repeat"), *args, "--cpu-no-denoising"], slot="b", timeout=60)
    subprocess.run([str(capture_bin), str(active), str(work / "cpu-rust-explicit"),
                    *args, "--cpu-no-denoising"], cwd=oracle.ROOT, check=True, timeout=120)
    baseline = read_capture(work / "cpu-java-baseline", QUALITY, oversample=3, radius=0)
    for tag in ("java-explicit", "java-repeat", "rust-explicit"):
        candidate = read_capture(work / f"cpu-{tag}", QUALITY, oversample=3, radius=0)
        compare(baseline, candidate, f"explicit CPU {tag}")
    print(f"explicit CPU capture ({platform.system()} {platform.machine()}): "
          "two fresh pinned Java captures and Rust matched public raster and decoded RGB", flush=True)
    if platform.system() in ("Linux", "Windows") and platform.machine().lower() in ("x86_64", "amd64"):
        def read_solid_capture(prefix, label):
            raster = prefix.with_suffix(".solid").read_bytes()
            rgb = prefix.with_suffix(".rgb").read_bytes()
            if len(rgb) != WIDTH * HEIGHT * 3 or not any(rgb):
                raise oracle.OracleError(f"invalid or blank solid RGB capture: {label}")
            w, h, lights = struct.unpack_from(">III", raster) if len(raster) >= 12 else (0, 0, 0)
            stride = 85 + 8 * lights
            if w < WIDTH or h < HEIGHT or lights != 2 or len(raster) != 12 + w * h * stride:
                raise oracle.OracleError(f"invalid solid raster dimensions: {label}")
            flags = raster[12::stride]
            if any(flag > 1 for flag in flags) or not any(flags):
                raise oracle.OracleError(f"invalid or empty solid occupancy flags: {label}")
            return raster, rgb

        solid_base = (oracle.ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
        solid_fast_optix = solid_base.replace("<flame ", '<flame ai_post_denoiser="OPTIX" ', 1)
        solid_off = solid_base.replace(' sld_render_shadow_type="FAST"', "", 1)
        solid_blob3d = solid_off.replace(
            'yzCoefs="1 0 0 1 0 2.4"',
            'yzCoefs="1 0 0 1 0 2.4" blob3D="0.25" blob3D_fx_priority="0" '
            'blob3D_low="0.2" blob3D_high="1.4" blob3D_waves="5.25"', 1)
        solid_off_diff = solid_off.replace(
            'sld_render_enabled="1"',
            'sld_render_enabled="1" sld_render_material_count="1" '
            'sld_render_material_ambient0="0.4" sld_render_material_diffuse0="0.6" '
            'sld_render_material_phong0="0.8" sld_render_material_phong_size0="12.0" '
            'sld_render_material_phong_red0="1.0" sld_render_material_phong_green0="0.9" '
            'sld_render_material_phong_blue0="0.8" sld_render_material_light_diif_func0="COSA_HALVE_SQUARE"',
            1,
        )
        solid_off_os3_mitchell = solid_off.replace(
            'oversample="1" filter="1.0"',
            'oversample="3" filter="1.0" filter_kernel="MITCHELL"',
            1,
        ).replace('fg_opacity="1.2"', 'fg_opacity="1.0"', 1).replace(
            'sld_render_ao_enabled="1"', 'sld_render_ao_enabled="0"', 1
        )
        solid_dof = solid_base.replace(
            "<flame ",
            '<flame cam_dof="0.35" new_dof="1" cam_dof_area="0.5" cam_dof_exponent="2.0" '
            'post_bokeh_filter_kernel="SINEPOW15" post_bokeh_intensity="0.005" '
            'post_bokeh_brightness="1.0" post_bokeh_size="2.0" post_bokeh_activation="0.2" ',
            1,
        )
        if (solid_fast_optix == solid_base or solid_off == solid_base or solid_blob3d == solid_off
                or solid_off_diff == solid_off or solid_off_os3_mitchell == solid_off
                or solid_dof == solid_base):
            raise oracle.OracleError("missing solid-no-denoising fixture anchor")
        solid_smooth = solid_base.replace(
            'sld_render_shadow_type="FAST"',
            'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="2.0"',
            1,
        )
        solid_cases = (
            ("solid-fast-optix", solid_fast_optix),
            ("solid-smooth", solid_smooth),
            ("solid-off", solid_off),
            ("solid-off-blob3d", solid_blob3d),
            ("solid-off-diff", solid_off_diff),
            ("solid-off-os3-mitchell", solid_off_os3_mitchell),
            ("solid-fast-dof", solid_dof),
        )

        def _run_solid_witness(name, content):
            flame_path = work / f"cpu-{name}.flame"
            flame_path.write_text(content, encoding="utf-8")
            java_runs = []
            for tag in ("a", "b"):
                prefix = work / f"cpu-{name}-java-{tag}"
                probe_pool.run([str(flame_path), str(prefix), *args, "--solid-no-denoising"], slot=tag)
                java_runs.append(read_solid_capture(prefix, f"{name}-java-{tag}"))
            if java_runs[0] != java_runs[1]:
                raise oracle.OracleError(f"explicit solid CPU {name}: Java did not repeat across JVMs")
            rust_prefix = work / f"cpu-{name}-rust"
            _run_cmd([str(capture_bin), str(flame_path), str(rust_prefix),
                      *args, "--solid-no-denoising"], cwd=oracle.ROOT, check=True, timeout=120)
            rust_out = read_solid_capture(rust_prefix, f"{name}-rust")
            if rust_out != java_runs[0]:
                raise oracle.OracleError(f"explicit solid CPU {name}: Rust raster or RGB differs from pinned Java")
            return java_runs[0]

        captured = _run_pool(
            [(name, lambda n=name, c=content: _run_solid_witness(n, c)) for name, content in solid_cases],
            workers,
            on_abort=probe_pool.close,
        )
        for left, right in (
            ("solid-off", "solid-fast-optix"),
            ("solid-smooth", "solid-off"),
            ("solid-smooth", "solid-fast-optix"),
            ("solid-off-blob3d", "solid-off"),
            ("solid-off-blob3d", "solid-fast-optix"),
            ("solid-off-os3-mitchell", "solid-off"),
            ("solid-fast-dof", "solid-fast-optix"),
        ):
            if any(a == b for a, b in zip(captured[left], captured[right])):
                raise oracle.OracleError(f"explicit solid CPU {left} must differ from {right} in both raster and RGB")
        if captured["solid-off-diff"][0] != captured["solid-off"][0] or captured["solid-off-diff"][1] == captured["solid-off"][1]:
            raise oracle.OracleError("explicit solid CPU solid-off-diff must preserve raster and change RGB vs solid-off")
        for tag, invalid, diagnostic in (
            ("smooth-neg", solid_base.replace('sld_render_shadow_type="FAST"',
                                              'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="-0.1"', 1),
             b"unsupported negative sld_render_shadow_smooth_radius"),
            ("oidn", solid_base.replace("<flame ", '<flame ai_post_denoiser="OIDN" ', 1),
             b"unsupported ai_post_denoiser"),
            ("bad-shadow-non-cosa", solid_off_diff.replace('sld_render_enabled="1"',
                                                     'sld_render_enabled="1" sld_render_shadow_type="BOGUS"', 1),
             b"unsupported solid shadow type"),
            ("fast-os7", solid_base.replace('oversample="1"', 'oversample="7"', 1),
             b"oversample must be in 1..=6"),
            ("bad-light-count", solid_base.replace('sld_render_ligtht_count="2"', 'sld_render_ligtht_count="17"', 1),
             b"unsupported sld_render_ligtht_count"),
        ):
            source = work / f"cpu-solid-bad-{tag}.flame"
            source.write_text(invalid, encoding="utf-8")
            rejected = work / f"cpu-solid-bad-{tag}-rust"
            refusal = subprocess.run([str(capture_bin), str(source), str(rejected),
                                      *args, "--solid-no-denoising"], cwd=oracle.ROOT, capture_output=True, timeout=120)
            if refusal.returncode != 21 or diagnostic not in refusal.stderr or list(work.glob(rejected.name + ".*")):
                raise oracle.OracleError(f"explicit solid CPU must reject {tag} before writing output")
        print(f"explicit solid CPU capture ({platform.system()} {platform.machine()}): "
              "FAST+OPTIX, SMOOTH, OFF, shadow-free blob3D, COSA_HALVE_SQUARE, and active SinePow15 DOF matched pinned Java; "
              "negative smooth radius, OIDN, and invalid shadow/oversample/light configs rejected", flush=True)
    return {"status": "exact", "fixture": "translation-only", "metadata": "OPTIX"}


def check(source, *, cpu_only=False):
    info = oracle.resolve_source(source)
    export = oracle.CACHE / info["export"]
    jdk = oracle.resolve_toolchain()
    artifacts = oracle.ROOT / "artifacts"
    artifacts.mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="whole-render.", dir=artifacts))
    workers = _worker_count()
    print(f"check-whole-render: artifacts={work} workers={workers}", flush=True)
    classes = work / "classes"
    classes.mkdir()
    probe = oracle.ROOT / "oracle/WholeRenderProbe.java"
    cp = oracle.classpath(export)
    probes = [str(probe)]
    if not cpu_only:
        probes.append(str(oracle.ROOT / "oracle/DocumentInteropProbe.java"))
    host = {"system": platform.system(), "machine": platform.machine()}
    linux_x86_64 = (host["system"], host["machine"]) == ("Linux", "x86_64")

    def _compile_java():
        _run_cmd([
            jdk["javac"], "-encoding", "ISO-8859-1", "-proc:none", "-cp", cp,
            "-sourcepath", str(export / "src"), "-d", str(classes), *probes,
        ], check=True, timeout=600)

    prep = _run_pool([
        ("javac", _compile_java),
        ("cargo", lambda: _build_rust_examples(work, include_solid=not cpu_only and linux_x86_64)),
    ], min(2, workers))
    rust_bins = prep["cargo"]
    capture_bin = rust_bins["capture_whole_render"]
    runtime_cp = os.pathsep.join((str(classes), str(export / "src"), str(export / "resources"), cp))
    provenance = {
        "platform": host, "conditional_checks": {},
        "suite": "whole-render-v84", "upstream_commit": info["upstream_commit"],
        "source_tree": info["source_tree"], "source_digest_sha256": info["source_digest_sha256"],
        "java_version": jdk["java_version"], "javac_version": jdk["javac_version"],
        "probe_sha256": oracle.sha256_file(probe), "workers": 1, "seed": SEED,
        "width": WIDTH, "height": HEIGHT, "quality": QUALITY, "scenes": {},
    }
    with _JavaProbePool(jdk["java"], runtime_cp, work, max_per_slot=workers) as probe_pool:
        if cpu_only:
            print(f"explicit CPU oracle: upstream {info['upstream_commit']}, Java {jdk['java_version']}", flush=True)
            check_cpu_no_denoising(probe_pool, work, capture_bin, workers)
            return
        provenance["parallel_workers"] = workers
        provenance["document_interop"] = check_document_interop(jdk, runtime_cp, work)
        if host["system"] == "Linux":
            provenance["explicit_cpu_capture"] = check_cpu_no_denoising(probe_pool, work, capture_bin, workers)
        _check_scenes_and_solid(
            jdk, runtime_cp, work, export, rust_bins, probe_pool, workers, host, linux_x86_64, provenance
        )
    (work / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n", encoding="utf-8")


def _check_scenes_and_solid(jdk, runtime_cp, work, export, rust_bins, probe_pool, workers, host, linux_x86_64, provenance):
    capture_bin = rust_bins["capture_whole_render"]
    scenes = {name: export / "resources/flames" / (name + ".flame") for name in SCENES}
    for name in ("chaos-transitions", "post-affine", "final-chain", "transform-opacity", "layer-rounds", "oversample-2", "oversample-3", "oversample-3-filtered", "legacy-mitchell", "legacy-mitchell-smooth", "legacy-gaussian", "adaptive-mitchell", "tone-controls", "transparent-alpha", "solid-background", "solid-background-rgba", "gradient-corners", "gradient-center", "zero-radius-gaussian", "zero-radius-sinepow", "neutral-fields", "white-level", "perspective-alias", "inactive-dof", "camera-translation", "translation-only", "camera-bank", "preserve-z", "elliptic", "pre-blur", "mobius-dragon", "smooth-palette", "post-stages", "hole-shapes", "w-boundary", "orbit-recovery", "complex-branches", "crop-hide-carry", "background-swirl", "waves22", "dc-carpet", "dc-cylinder2", "waves2-radial", "bwraps7", "pre-waves22", "bipolar-ejulia", "waveblur", "lazysusan", "weighted-rhodonea", "circlize-modulus", "cellular-color", "cubic-color"):
        if name in ("complex-branches", "pre-waves22", "bipolar-ejulia") and not linux_x86_64:
            provenance["conditional_checks"][name] = "not_applicable"
            print(f"{name}: not applicable outside Linux x86-64", flush=True)
            continue
        scenes[name] = oracle.ROOT / "fixtures" / (name + ".flame")
    scenes["affine3d"] = oracle.ROOT / "fixtures/affine3d.flame"
    if host["system"] == "Linux":
        scene = oracle.ROOT / "fixtures/fallback-gradient-map.flame"
        scenes["fallback-gradient-map"] = scene
        text = scene.read_text(encoding="utf-8")
        complement, fields = re.subn(r' gradient_map_\w+="[^"]*"', "", text)
        if fields != 4:
            raise oracle.OracleError("expected four explicit fallback settings")
        path = work / "fallback-gradient-map-complement.flame"
        path.write_text(complement.replace("<flame ", '<flame smooth_gradient="1" gradient_map_hoffset="0.29" gradient_map_lcolor_scale="0.61" ', 1), encoding="utf-8")
        scenes["fallback-gradient-map-complement"] = path
    else:
        provenance["conditional_checks"]["fallback-gradient-map"] = "not_applicable"
    for name, dimensions, rgba in (
        ("image-backdrop-scaled", (7, 5), False),
        ("image-backdrop-native", (WIDTH, HEIGHT), False),
        ("image-backdrop-rgba", (7, 5), True),
    ):
        directory = work / name
        directory.mkdir()
        scene = directory / "input.flame"
        scene.write_bytes((oracle.ROOT / "fixtures/image-backdrop.flame").read_bytes())
        write_backdrop(directory / "backdrop.png", *dimensions, rgba=rgba)
        scenes[name] = scene
    for name in ("eclipse", "foci", "csin-final"):
        scenes[name] = oracle.ROOT / f"fixtures/{name}.flame"
    combined = scenes["dc-cylinder2"].read_text(encoding="utf-8")
    marker = '<xform dc_cylinder2='
    if combined.count(marker) != 1:
        raise oracle.OracleError("expected one direct-color cylinder control")
    weighted_cylinder = work / "affine-perlin-cylinder.flame"
    weighted_cylinder.write_text(combined.replace(marker,
        '<xform foci="0.16" wfield_type="PERLIN_NOISE" wfield_input="AFFINE" '
        'wfield_noise_seed="932" wfield_noise_frequency="1.7" '
        'wfield_var_amount_intensity="0.8" dc_cylinder2='), encoding="utf-8")
    scenes["affine-perlin-cylinder"] = weighted_cylinder
    base = scenes["chaos-transitions"].read_text(encoding="utf-8")
    weights = {
        "affine-value-amount": ("VALUE_NOISE", "var_amount"),
        "affine-perlin-amount": ("PERLIN_NOISE", "var_amount"),
        "affine-perlin-color": ("PERLIN_NOISE", "color"),
        "affine-perlin-jitter": ("PERLIN_NOISE", "jitter"),
        "affine-value-eclipse-shift": ("VALUE_NOISE", "var_param1"),
    }
    marker = '<xform weight="0.625"'
    if base.count(marker) != 1:
        raise oracle.OracleError("expected one weighting control transform")
    for name, (mode, effect) in weights.items():
        attributes = (f'wfield_type="{mode}" wfield_input="AFFINE" '
                      f'wfield_noise_seed="932" wfield_noise_frequency="1.7" '
                      f'wfield_{effect}_intensity="0.8" ')
        if effect == "jitter":
            attributes += 'post="0.92 0.13 -0.07 1.04 0.21 -0.17" '
        if effect == "var_param1":
            attributes += ('eclipse="0.28" eclipse_shift="0.65" '
                           'wfield_var_param1_var_name="eclipse" wfield_var_param1_param_name="shift" ')
        scenes[name] = work / f"{name}.flame"
        scenes[name].write_text(base.replace(marker, '<xform ' + attributes + 'weight="0.625"'), encoding="utf-8")
    if host["system"] == "Linux":
        scenes["point-symmetry"] = work / "point-symmetry.flame"
        scenes["point-symmetry"].write_text(base.replace('<flame ',
            '<flame cam_pitch="17" cam_yaw="23" cam_persp="-0.21" post_symmetry_type="POINT" '
            'post_symmetry_order="5" post_symmetry_centre_x="-0.19" post_symmetry_centre_y="-0.35" ', 1), encoding="utf-8")
        motion = ('frame="3" motion_blur_length="6" motion_blur_timestep="0.29" motion_blur_decay="0.32" '
                  'camYawCurve_enabled="true" camYawCurve_interpolation="SPLINE" camYawCurve_point_count="2" '
                  'camYawCurve_x0="2" camYawCurve_y0="-25" camYawCurve_x1="5" camYawCurve_y1="65" '
                  'camBankCurve_enabled="true" camBankCurve_interpolation="LINEAR" camBankCurve_point_count="2" '
                  'camBankCurve_x0="2" camBankCurve_y0="13" camBankCurve_x1="5" camBankCurve_y1="-39" ')
        scenes["motion-packets"] = work / "motion-packets.flame"
        scenes["motion-packets"].write_text(base.replace('<flame ', '<flame ' + motion +
            'cam_pitch="0.2" cam_persp="-0.18" post_symmetry_type="POINT" post_symmetry_order="5" ', 1), encoding="utf-8")
    else:
        for name in ("point-symmetry", "motion-packets"):
            provenance["conditional_checks"][name] = "not_applicable"
    waves3 = base
    waves3, count = re.subn(r'linear3D="1"',
        'linear3D="0.79" waves3="0.21" waves3_scalex="2.446" waves3_scaley="0.05" '
        'waves3_freqx="7" waves3_freqy="13" waves3_sx_freq="0" waves3_sy_freq="2"', waves3, count=1)
    if count != 1:
        raise oracle.OracleError("expected a linear transform for the Waves3 control")
    scenes["waves3"] = work / "waves3.flame"
    scenes["waves3"].write_text(waves3, encoding="utf-8")
    post = scenes["post-stages"].read_text(encoding="utf-8")
    point_hide, removed = re.subn(r"(?m)^  <finalxform .*\n", "", post)
    if removed != 1:
        raise oracle.OracleError("missing terminal circle crop")
    mirror = point_hide.replace('post_mirror_wf="1"',
        'post_mirror_wf="0.37" post_mirror_wf_xshift="0.08" '
        'post_mirror_wf_yshift="-0.09" post_mirror_wf_yscale="0.92"').replace(
        'post_spherical="0.18"', 'post_spherical="0.18" post_mirror_wf="0.41"')
    for name, base, modified in (
        ("post-circle-hide", post, post.replace('post_circlecrop_zero="0"', 'post_circlecrop_zero="1"')),
        ("post-point-hide", post, point_hide),
        ("post-mirror-axes", point_hide, mirror),
        ("post-point-exact", mirror, mirror.replace(
            'post_point_crop_x_offset="0.12" post_point_crop_x_width="0.1"',
            'post_point_crop_point_hide_enable="0.6" post_point_crop_point_crop_enable="0.6"')),
    ):
        if base == modified:
            raise oracle.OracleError(f"{name}: control did not modify the fixture")
        scenes[name] = work / f"{name}.flame"
        scenes[name].write_text(modified, encoding="utf-8")
    def _run_scene(name, scene):
        layers = {"layer-rounds": 3, "orbit-recovery": 2, "motion-packets": 7}.get(name, 1)
        oversample, radius = {"background-swirl": (2, 1), "oversample-2": (2, 1), "oversample-3": (3, 0), "neutral-fields": (3, 0), "white-level": (3, 0), "perspective-alias": (3, 0), "inactive-dof": (3, 0), "camera-translation": (3, 0), "translation-only": (3, 0), "camera-bank": (3, 0), "preserve-z": (3, 0), "crop-hide-carry": (3, 0), "elliptic": (3, 0), "pre-blur": (3, 0), "zero-radius-gaussian": (3, 0), "zero-radius-sinepow": (3, 0), "oversample-3-filtered": (3, 1), "adaptive-mitchell": (2, 1), "tone-controls": (2, 1), "hole-shapes": (1, 0), "w-boundary": (1, 0), "orbit-recovery": (1, 0), "complex-branches": (1, 0)}.get(name, (1, 1))
        legacy_filter = {"legacy-mitchell": (0.75, "MITCHELL", 4),
                         "legacy-mitchell-smooth": (0.75, "MITCHELL_SMOOTH", 4),
                         "legacy-gaussian": (0.5, "GAUSSIAN", 1)}.get(name)
        expected_border = None
        if legacy_filter:
            radius, _, expected_border = legacy_filter
            oversample = 3
        extra_conditionals = {}
        record = {"input_sha256": oracle.sha256_file(scene), "layer_count": layers,
                  "oversample": oversample, "filter_radius": radius, "runs": {}}

        image_backdrop = name.startswith("image-backdrop-")
        channels = 4 if image_backdrop or name in ("transparent-alpha", "solid-background-rgba", "gradient-center", "background-swirl", "waves22", "dc-carpet", "waves2-radial", "bwraps7", "pre-waves22", "bipolar-ejulia", "waveblur", "lazysusan", "weighted-rhodonea", "circlize-modulus", "cellular-color", "cubic-color") else 3
        if image_backdrop:
            record["background_png_sha256"] = oracle.sha256_file(scene.parent / "backdrop.png")
        pixel_format = "rgba" if channels == 4 else "rgb"
        record["pixel_format"] = pixel_format
        kernel = "MITCHELL_SINEPOW" if name in ("adaptive-mitchell", "tone-controls") else "MITCHELL_SMOOTH"
        if name == "zero-radius-gaussian":
            kernel = "GAUSSIAN"
        if name == "zero-radius-sinepow":
            kernel = "SINEPOW10"
        if legacy_filter:
            kernel = legacy_filter[1]
            record["expected_border"] = expected_border
        record["filter_kernel"] = kernel

        def run(label, quality, amount=AA_AMOUNT, source_flame=scene, expected_kernel=kernel, aa_radius=AA_RADIUS, *, hits_per_sample=6 if name in ("point-symmetry", "motion-packets") else 1, corpus=name.startswith("fallback-gradient-map") or name in ("point-symmetry", "motion-packets")):
            prefix = work / f"{name}-{label}"
            probe_pool.run([
                str(source_flame), str(prefix),
                str(WIDTH), str(HEIGHT), str(quality), str(SEED), str(amount), str(aa_radius),
                *(["--corpus"] if corpus else [str(layers), str(oversample), str(radius),
                   expected_kernel, str(channels == 4).lower()]),
            ], slot="b" if label == "b" else "a", cwd=source_flame.parent if image_backdrop else None)
            raster, rgb, hits, budget = read_capture(
                prefix, quality, layers, oversample, radius, channels,
                hits_per_sample=hits_per_sample, expected_border=expected_border)
            record["runs"][label] = {
                "quality": quality, "hits": hits, "sample_budget": budget,
                "antialias_amount": amount, "antialias_radius": aa_radius,
                **{suffix + "_sha256": oracle.sha256_file(prefix.with_suffix("." + suffix))
                   for suffix in ("raster", pixel_format, "png")},
            }
            return raster, rgb, hits, budget

        a = run("a", QUALITY)
        if name == "cubic-color":
            text = scene.read_text(encoding="utf-8")
            for tag, old, new in (
                ("disabled-cubic", 'wfield_color_intensity="4.2"', 'wfield_color_intensity="0"'),
                ("affine-cubic", 'wfield_input="POSITION"', 'wfield_input="AFFINE"'),
            ):
                if text.count(old) != 1:
                    raise oracle.OracleError(f"expected one cubic control attribute: {old}")
                control_path = work / f"{tag}.flame"
                control_path.write_text(text.replace(old, new), encoding="utf-8")
                control = run(tag, QUALITY, source_flame=control_path)
                if control[2] != a[2] or control[0] == a[0] or control[1] == a[1]:
                    raise oracle.OracleError(f"{tag} must change raster colors and pixels, not hit totals")
                record["runs"][tag]["input_sha256"] = oracle.sha256_file(control_path)
        if name in weights or name == "affine-perlin-cylinder":
            effect = weights[name][1] if name in weights else "var_amount"
            text = scene.read_text(encoding="utf-8")
            key = f'wfield_{effect}_intensity'
            if text.count(f'{key}="0.8"') != 1:
                raise oracle.OracleError(f"{name}: expected exactly one active {key}")
            control_path = work / f"{name}-disabled.flame"
            control_path.write_text(text.replace(f'{key}="0.8"', f'{key}="0"'), encoding="utf-8")
            control = run("disabled-effect", QUALITY, source_flame=control_path)
            if control[0] == a[0] or control[1] == a[1]:
                raise oracle.OracleError(f"{name}: disabling {key} must change both raster and pixels")
            record["runs"]["disabled-effect"]["input_sha256"] = oracle.sha256_file(control_path)
        if name == "cellular-color":
            text = scene.read_text(encoding="utf-8")
            modified, fields = re.subn(r'wfield_color_intensity="[^"]*"', 'wfield_color_intensity="0"', text)
            if fields != 2:
                raise oracle.OracleError("expected two cellular color intensities")
            control_path = work / "cellular-color-disabled.flame"
            control_path.write_text(modified, encoding="utf-8")
            control = run("disabled-color", QUALITY, source_flame=control_path)
            if control[2] != a[2] or control[0] == a[0] or control[1] == a[1]:
                raise oracle.OracleError("disabling cellular color must change raster colors and pixels, not hit totals")
            record["runs"]["disabled-color"]["input_sha256"] = oracle.sha256_file(control_path)
        if name == "fallback-gradient-map":
            text = scene.read_text(encoding="utf-8")
            changed, fields = re.subn(r' gradient_map(?:_\w+)?="[^"]*"', "", text)
            if fields != 5:
                raise oracle.OracleError("expected one fallback map and four settings")
            control_path = work / "fallback-gradient-map-omitted.flame"
            control_path.write_text(changed, encoding="utf-8")
            control = run("omitted-map", QUALITY, source_flame=control_path)
            if a[2] != control[2] or a[0] == control[0] or a[1] == control[1]:
                raise oracle.OracleError("omitting fallback map must keep hits but change raster colors and pixels")
            record["runs"]["omitted-map"]["input_sha256"] = oracle.sha256_file(control_path)
        if name == "background-swirl":
            text = scene.read_text(encoding="utf-8")
            waves_omitted, fields = re.subn(r' waves22(?:_\w+)?="[^"]*"', "", text)
            if fields != 4:
                raise oracle.OracleError("expected one enforced-pre Waves22 and its settings")
            waves_path = work / "background-swirl-waves-omitted.flame"
            waves_path.write_text(waves_omitted, encoding="utf-8")
            waves_control = run("omitted-background-waves22", QUALITY, source_flame=waves_path)
            if a[0] != waves_control[0] or a[1] == waves_control[1]:
                raise oracle.OracleError("background Waves22 must change RGBA but not the orbit raster")
            record["runs"]["omitted-background-waves22"]["input_sha256"] = oracle.sha256_file(waves_path)
            print(f"{name}: removing background Waves22 preserves raster and changes RGBA", flush=True)
            omitted, fields = re.subn(r"(?m)^  <bgxform [^\n]+ />\n", "", text)
            if fields != 2:
                raise oracle.OracleError("expected two background transforms")
            path = work / "background-swirl-omitted.flame"
            path.write_text(omitted, encoding="utf-8")
            control = run("omitted-background-transforms", QUALITY, source_flame=path)
            if a[0] != control[0] or a[1] == control[1]:
                raise oracle.OracleError("background transforms must change RGBA but not the orbit raster")
            record["runs"]["omitted-background-transforms"]["input_sha256"] = oracle.sha256_file(path)
            print(f"{name}: removing background transforms preserves raster and changes RGBA", flush=True)
        if name == "crop-hide-carry":
            text = scene.read_text(encoding="utf-8")
            selector = 'pre_crop_zero="2"'
            if text.count(selector) != 1:
                raise oracle.OracleError("expected one out-of-range pre_crop_zero")

            def crop_control(label, zero, scatter=0):
                path = work / f"{name}-{label}.flame"
                path.write_text(text.replace(selector, f'pre_crop_zero="{zero}" pre_crop_scatter_area="{scatter}"'),
                                encoding="utf-8")
                reference = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                return path, reference

            _, hide = crop_control("zero-clamped-high", 1)
            compare(a, hide, "crop zero upper clamp", channels)
            for edge in (-1, 1):
                label = f"scatter-outside-{edge}"
                path, scattered = crop_control(label, -2, 2 * edge)
                _, clamped = crop_control(f"scatter-clamped-{edge}", 0, edge)
                compare(clamped, scattered, label + " Java setter clamps", channels)
                if a[0] == scattered[0] or a[1] == scattered[1]:
                    raise oracle.OracleError("crop hide and scatter must differ in raster and RGB")
                prefix = work / f"{name}-rust-{label}"
                subprocess.run([
                    str(capture_bin), str(path), str(prefix),
                    str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS),
                ], check=True, timeout=120)
                compare(scattered, read_capture(prefix, QUALITY, layers, oversample, radius, channels), label, channels)
            print(f"{name}: Java setter clamp controls and Rust scatter captures match exactly", flush=True)
        if name == "pre-blur":
            text = scene.read_text(encoding="utf-8")
            omitted, fields = re.subn(r' (?:linear3D|pre_blur)_fx_priority="[^"]*"', "", text)
            if fields != 2:
                raise oracle.OracleError("expected two explicit native priorities")
            path = work / "pre-blur-omitted-priorities.flame"
            path.write_text(omitted, encoding="utf-8")
            compare(a, run("omitted-priorities", QUALITY, source_flame=path), "explicit native priorities", channels)
            record["runs"]["omitted-priorities"]["input_sha256"] = oracle.sha256_file(path)
            print(f"{name}: default priorities match omission", flush=True)
        if name == "final-chain":
            text = scene.read_text(encoding="utf-8")
            omitted_chaos, rows = re.subn(r'(<finalxform[^>]*?) chaos="[^"]*"', r'\1', text)
            if rows != 2:
                raise oracle.OracleError("expected two final chaos rows")
            path = work / "final-chain-omitted-chaos.flame"
            path.write_text(omitted_chaos, encoding="utf-8")
            compare(a, run("omitted-final-chaos", QUALITY, source_flame=path), "final chaos omission", channels)
            record["runs"]["omitted-final-chaos"]["input_sha256"] = oracle.sha256_file(path)
            print(f"{name}: final chaos rows match omission in raster and RGB", flush=True)
            for label, attr in (("omit-final-diffusion", '<finalxform color_type="DIFFUSION"'),
                                ("omit-orbit-none", '<xform color_type="NONE"')):
                if text.count(attr) != 1:
                    raise oracle.OracleError(f"{label}: expected unique color mode")
                path = work / f"final-chain-{label}.flame"
                path.write_text(text.replace(attr, attr.split()[0]), encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if a[0] == control[0] or a[1] == control[1] or a[2] != control[2]:
                    raise oracle.OracleError(f"{label}: expected color change at fixed hit count")
                print(f"{name}: {label} changes raster color and RGB at fixed hit count", flush=True)
            first_final = '<finalxform color_type="DIFFUSION" weight="0"'
            second_final = '<finalxform color_type="NONE" coefs='
            if text.count(first_final) != 1 or text.count(second_final) != 1:
                raise oracle.OracleError("expected one final of each color mode")
            first_entry = re.search(r'<palette[^>]*>\s*([0-9A-Fa-f]{6})', text)
            if not first_entry or int(first_entry[1], 16) == 0:
                raise oracle.OracleError("initial-black control requires a nonblack palette entry zero")
            for label, variant in (
                ("reverse-final-color", text.replace(first_final, '<finalxform color_type="NONE" weight="0"').replace(second_final, '<finalxform color_type="DIFFUSION" color="0.36" coefs=')),
                ("initial-black", re.sub(r'<((?:final)?xform)(?: color_type="[^"]*")?', r'<\1 color_type="NONE"', text).replace('background="0 0 0"', 'background="0.3 0.4 0.5"')),
            ):
                path = work / f"final-chain-{label}.flame"
                path.write_text(variant, encoding="utf-8")
                reference = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                prefix = work / f"final-chain-rust-{label}"
                subprocess.run([
                    str(capture_bin), str(path), str(prefix),
                    str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS),
                ], check=True, timeout=120)
                compare(reference, read_capture(prefix, QUALITY, layers, oversample, radius, channels), label, channels)
                if label == "initial-black" and any(r or g or b for _, r, g, b in struct.iter_unpack(">ifff", reference[0][8:])):
                    raise oracle.OracleError("NONE-only orbit must accumulate black samples")
                print(f"{name}: {label} Rust matches Java raster and RGB", flush=True)
        if name == "legacy-mitchell-smooth":
            text = scene.read_text(encoding="utf-8")
            omitted = text.replace(' filter_type="GLOBAL_SHARPENING"', "")
            if omitted == text:
                raise oracle.OracleError("missing fixed sharpening type")
            path = work / "legacy-mitchell-smooth-omitted-type.flame"
            path.write_text(omitted, encoding="utf-8")
            compare(a, run("omitted-type", QUALITY, source_flame=path), "omitted Mitchell Smooth filter type", channels)
            record["runs"]["omitted-type"]["input_sha256"] = oracle.sha256_file(path)
            print(f"{name}: omitted filter type matches explicit sharpening", flush=True)
        if name == "zero-radius-sinepow":
            text = scene.read_text(encoding="utf-8")
            omitted, fields = re.subn(r' (?:filter_comparison_line|orientation|swarm_size|hue|lightness|de_radius|de_curve|de_comparison_line)="[^"]*"', "", text)
            if fields != 8:
                raise oracle.OracleError("expected eight legacy still fields")
            path = work / "zero-radius-sinepow-omitted.flame"
            path.write_text(omitted, encoding="utf-8")
            compare(a, run("omitted-legacy", QUALITY, source_flame=path), "legacy still fields at radius zero", channels)
            record["runs"]["omitted-legacy"]["input_sha256"] = oracle.sha256_file(path)
            print(f"{name}: legacy still fields preserve raster and RGB", flush=True)

            active = text.replace('de_radius="0"', 'de_radius="1.25"')
            if active == text:
                raise oracle.OracleError("missing zero density radius fixture value")
            active_path = work / "zero-radius-sinepow-density-request.flame"
            active_path.write_text(active, encoding="utf-8")
            active_ref = run("density-request", QUALITY, source_flame=active_path)
            compare(a, active_ref, "Java density radius override", channels)
            prefix = work / "zero-radius-sinepow-density-request-rust"
            subprocess.run([
                str(capture_bin), str(active_path), str(prefix),
                str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--corpus",
            ], check=True, timeout=120)
            compare(active_ref, read_capture(prefix, QUALITY, layers, oversample, radius, channels,
                    expected_border=expected_border), "Rust audit density radius override", channels)
            record["runs"]["density-request"]["input_sha256"] = oracle.sha256_file(active_path)
            print(f"{name}: opt-in Rust density request matches Java on a nonzero document radius", flush=True)
        if name in ("camera-translation", "translation-only"):
            text = scene.read_text(encoding="utf-8")
            for axis in "xyz":
                modified, replacements = re.subn(fr' cam_pos_{axis}="[^"]*"', "", text)
                if replacements != 1:
                    raise oracle.OracleError(f"{name}: expected one cam_pos_{axis} attribute")
                label = f"omit-position-{axis}"
                path = work / f"{name}-{label}.flame"
                path.write_text(modified, encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if a[0] == control[0] or a[1] == control[1]:
                    raise oracle.OracleError(f"{name}: removing camera {axis} translation must change raster and RGB")
            print(f"{name}: each camera translation axis changes bins and pixels", flush=True)
        if name == "inactive-dof":
            text = scene.read_text(encoding="utf-8")
            for label, modified in (
                ("omitted-dof", re.sub(r' (?:cam_[xyz]focus|cam_zpos|cam_dof\w*|new_dof)="[^"]*"', "", text)),
                ("legacy-disabled-dof", text.replace('new_dof="1"', 'new_dof="0"')),
                ("active-dof", text.replace('cam_dof="0"', 'cam_dof="0.2"')),
                ("active-legacy-dof", text.replace('cam_dof="0"', 'cam_dof="0.2"').replace('new_dof="1"', 'new_dof="0"')),
                ("active-legacy-default-depth", text.replace('cam_dof="0"', 'cam_dof="0.2"').replace('new_dof="1"', 'new_dof="0"').replace(' cam_zpos="0.9"', "")),
            ):
                if modified == text:
                    raise oracle.OracleError(f"{label}: control did not modify the fixture")
                path = work / f"{name}-{label}.flame"
                path.write_text(modified, encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if label == "active-legacy-dof":
                    legacy_active = control
                elif label == "active-legacy-default-depth":
                    if legacy_active[0] == control[0] or legacy_active[1] == control[1]:
                        raise oracle.OracleError("legacy focal depth must change bins and pixels with blur on")
                elif label != "active-dof":
                    compare(a, control, label, channels)
                elif a[0] == control[0] or a[1] == control[1]:
                    raise oracle.OracleError(f"{name}: active DOF must change bins and pixels")
            print(f"{name}: disabled (legacy and new) and omitted DOF match; active DOF changes bins and pixels; legacy focal depth matters only with blur on", flush=True)
        if name == "pre-blur":
            text = scene.read_text(encoding="utf-8")
            for label, attr in (("without-zero-pre-blur", ' pre_blur="0.0"'),
                                ("without-final-pre-blur", ' pre_blur="0.08"')):
                if text.count(attr) != 1:
                    raise oracle.OracleError(f"{label}: missing unique pre-blur amount")
                path = work / f"pre-blur-{label}.flame"
                path.write_text(text.replace(attr, ""), encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if a[0] == control[0] or a[1] == control[1]:
                    raise oracle.OracleError(f"{label} must change the raster and RGB")
            print("pre-blur: removing zero-amount or final pre blur changes raster and RGB", flush=True)
        if name == "elliptic":
            text = scene.read_text(encoding="utf-8")
            for label, old, new in (
                ("explicit-default", 'elliptic="0.35"', 'elliptic="0.35" elliptic_mode="1"'),
                ("changed-original-mode", 'elliptic_mode="0"', 'elliptic_mode="1"'),
            ):
                if text.count(old) != 1:
                    raise oracle.OracleError(f"{label}: missing unique elliptic selector")
                path = work / f"elliptic-{label}.flame"
                path.write_text(text.replace(old, new), encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if label == "explicit-default":
                    compare(a, control, label, channels)
                elif a[0] == control[0] or a[1] == control[1]:
                    raise oracle.OracleError("elliptic mode must change the raster and RGB")
            print("elliptic: explicit mode 1 matches default; changing mode 0 changes raster and RGB", flush=True)
        if name == "preserve-z":
            text = scene.read_text(encoding="utf-8")
            unclipped = text.replace('post_crop_zero="1"', 'post_crop_zero="0"')
            if unclipped == text:
                raise oracle.OracleError("missing final crop hide selector")
            path = work / "preserve-z-crop-scatter.flame"
            path.write_text(unclipped, encoding="utf-8")
            scatter_control = run("final-crop-scatter", QUALITY, source_flame=path)
            record["runs"]["final-crop-scatter"]["input_sha256"] = oracle.sha256_file(path)
            if a[0] == scatter_control[0] or a[1] == scatter_control[1]:
                raise oracle.OracleError("final crop hide must change raster and RGB")
            print("preserve-z: final crop hide changes raster and RGB relative to scatter", flush=True)
            without_depth, removed = re.subn(r' zbuffer_(?:scale|bias|shift|filename)="[^"]*"', "", text)
            if removed != 4:
                raise oracle.OracleError("expected four depth export settings")
            path = work / "preserve-z-omitted-depth-export.flame"
            path.write_text(without_depth, encoding="utf-8")
            depth_control = run("omitted-depth-export", QUALITY, source_flame=path)
            record["runs"]["omitted-depth-export"]["input_sha256"] = oracle.sha256_file(path)
            compare(a, depth_control, "depth export settings in a color still", channels)
            print(f"{name}: depth export settings preserve raster and RGB", flush=True)
            disabled = text.replace(' preserve_z="1"', ' preserve_z="0"')
            if disabled == text:
                raise oracle.OracleError("missing preserve-Z selector")
            path = work / "preserve-z-disabled.flame"
            path.write_text(disabled, encoding="utf-8")
            control = run("disabled-preserve-z", QUALITY, source_flame=path)
            record["runs"]["disabled-preserve-z"]["input_sha256"] = oracle.sha256_file(path)
            if a[0] == control[0] or a[1] == control[1]:
                raise oracle.OracleError("preserve-Z must change the raster and RGB")
            print(f"{name}: disabling preserve-Z changes raster and RGB", flush=True)
        if name == "camera-bank":
            text = scene.read_text(encoding="utf-8")
            without_bank = text.replace(' cam_roll="-0.37"', "")
            if without_bank == text:
                raise oracle.OracleError("missing bank-only control attribute")
            path = work / "camera-bank-omitted.flame"
            path.write_text(without_bank, encoding="utf-8")
            control = run("omitted-bank", QUALITY, source_flame=path)
            record["runs"]["omitted-bank"]["input_sha256"] = oracle.sha256_file(path)
            if a[0] == control[0] or a[1] == control[1]:
                raise oracle.OracleError("camera bank alone must change raster and RGB")
            print(f"{name}: camera bank alone changes raster and RGB with rotate held fixed", flush=True)
        if name == "perspective-alias":
            text = scene.read_text(encoding="utf-8")
            timeline, removed = re.subn(r' (?:frame|frame_count|fps)="[^"]*"', "", text)
            if removed != 3:
                raise oracle.OracleError("expected three timeline attributes")
            path = work / f"{name}-omitted-timeline.flame"
            path.write_text(timeline, encoding="utf-8")
            control = run("omitted-timeline", QUALITY, source_flame=path)
            record["runs"]["omitted-timeline"]["input_sha256"] = oracle.sha256_file(path)
            compare(a, control, "static timeline metadata", channels)
            print(f"{name}: static timeline metadata preserves raster and RGB", flush=True)
            for label, attrs in (("legacy-spelling", 'cam_perspective="0.6"'),
                                 ("both-spellings", 'cam_perspective="0.6" cam_persp="0.15"')):
                path = work / f"{name}-{label}.flame"
                path.write_text(text.replace('cam_persp="0.6"', attrs), encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                compare(a, control, label, channels)
                prefix = work / f"{name}-{label}-rust"
                subprocess.run([str(capture_bin), str(path), str(prefix),
                                str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS)],
                               check=True, timeout=600)
                compare(control, read_capture(prefix, QUALITY, layers, oversample, radius, channels), label, channels)
            alternate = work / f"{name}-alternate.flame"
            alternate.write_text(text.replace('cam_persp="0.6"', 'cam_persp="0.15"'), encoding="utf-8")
            control = run("alternate-perspective", QUALITY, source_flame=alternate)
            record["runs"]["alternate-perspective"]["input_sha256"] = oracle.sha256_file(alternate)
            if a[0] == control[0] or a[1] == control[1]:
                raise oracle.OracleError(f"{name}: changing perspective must change raster and pixels")
            print(f"{name}: both spellings and precedence match; alternate perspective changes bins and pixels", flush=True)
        if name == "transform-opacity":
            text = scene.read_text(encoding="utf-8")
            for label, variant in (
                ("omitted-final-opacity", text.replace('<finalxform opacity="0.0"', '<finalxform')),
                ("normal-draw", re.sub(r'(<xform) opacity="[^"]*"', r'\1', text)),
            ):
                if variant == text:
                    raise oracle.OracleError(f"{label}: opacity control did not modify the fixture")
                path = work / f"{name}-{label}.flame"
                path.write_text(variant, encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if label == "omitted-final-opacity":
                    compare(a, control, label, channels)
                elif control[2] <= a[2] or control[1] == a[1]:
                    raise oracle.OracleError("hidden and stochastic opacity must reduce hits and change RGB")
            print(f"{name}: final opacity matches omission; hidden and stochastic opacity reduce hits and change RGB", flush=True)
        if name in ("white-level", "adaptive-mitchell"):
            text = scene.read_text(encoding="utf-8")
            for channel in ("red", "green", "blue"):
                label = f"default-balance-{channel}"
                variant, removed = re.subn(fr' balancing_{channel}="[^"]*"', "", text)
                if removed != 1:
                    raise oracle.OracleError(f"{name}: expected one {channel} balance attribute")
                path = work / f"{name}-{label}.flame"
                path.write_text(variant, encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                index = ("red", "green", "blue").index(channel)
                changed = [i for i in range(channels) if a[1][i::channels] != control[1][i::channels]]
                if a[0] != control[0] or changed != [index]:
                    raise oracle.OracleError(f"{name}: {channel} balance must change only its decoded channel")
            print(f"{name}: each balance control changes only its decoded channel, not the raster", flush=True)
        if name == "white-level":
            text = scene.read_text(encoding="utf-8")
            omitted, removed = re.subn(r' mod_(?:gamma|contrast|saturation|hue)(?:_speed)?="0\.0"', "", text)
            if removed != 8:
                raise oracle.OracleError("expected eight neutral transform modifier attributes")
            for label, variant in [("omitted-modifiers", omitted)] + [
                (f"active-mod-{key}", text.replace(f'mod_{key}="0.0"', f'mod_{key}="{amount}"'))
                for key, amount in (("gamma", 0.5), ("contrast", 0.5), ("saturation", -0.5), ("hue", 0.25))
            ]:
                path = work / f"{name}-{label}.flame"
                path.write_text(variant, encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if label == "omitted-modifiers":
                    compare(a, control, label, channels)
                elif a[0] == control[0] or a[1] == control[1]:
                    raise oracle.OracleError(f"{label}: modifier must change raster colors and RGB")
            print(f"{name}: zero transform modifiers match omission; each active modifier changes raster colors and RGB", flush=True)
            path = work / "white-level-default.flame"
            text = scene.read_text(encoding="utf-8")
            path.write_text(text.replace(' white_level="150.0"', ""), encoding="utf-8")
            default = run("default-white-level", QUALITY, source_flame=path)
            record["runs"]["default-white-level"]["input_sha256"] = oracle.sha256_file(path)
            if a[0] != default[0] or a[1] == default[1]:
                raise oracle.OracleError(f"{name}: default must change RGB without changing bins")
            print(f"{name}: default changes RGB without changing bins", flush=True)
        if name == "neutral-fields":
            text = scene.read_text(encoding="utf-8")
            def field_control(label, modified, *, hits_per_sample=1):
                if modified == text:
                    raise oracle.OracleError(f"{label}: control did not modify the fixture")
                path = work / f"{name}-{label}.flame"
                path.write_text(modified, encoding="utf-8")
                result = run(label, QUALITY, source_flame=path, hits_per_sample=hits_per_sample)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                return result

            no_metadata, removed = re.subn(r' meta_info_(?:uuid|author|creation_time|comment|tags)="[^"]*"', "", text)
            no_metadata, names = re.subn(r'(<(?:final)?xform) name="[^"]*"', r'\1', no_metadata)
            if (removed, names) != (5, 2):
                raise oracle.OracleError("expected five metadata fields and two transform labels")
            compare(a, field_control("omitted-metadata", no_metadata), "flame metadata and transform names", channels)
            print(f"{name}: metadata and transform labels preserve raster and RGB", flush=True)

            no_material, removed = re.subn(r' material(?:_speed)?="0\.0"', "", text)
            if removed != 4:
                raise oracle.OracleError("expected material defaults on ordinary and final transforms")
            compare(a, field_control("omitted-material", no_material), "zero material defaults", channels)
            print(f"{name}: zero transform materials preserve raster and RGB", flush=True)

            no_curves, removed = re.subn(r' grad_edit_(?:hue|saturation|luminosity)_curve_\w+="[^"]*"', "", text)
            if removed != 39:
                raise oracle.OracleError("expected 39 gradient editor attributes")
            editor_control = field_control("omitted-gradient-editor-curves", no_curves)
            compare(a, editor_control, "disabled gradient editor curves", channels)
            sparse_curves = field_control("sparse-gradient-editor-curves", text.replace(
                ' grad_edit_hue_curve_x1="255" grad_edit_hue_curve_y1="190"', ""))
            compare(a, sparse_curves, "disabled editor curves with omitted coordinates", channels)
            print(f"{name}: complete and sparse gradient editor curves preserve the serialized palette render", flush=True)
            no_profiles = field_control("omitted-profiles", text.replace(' resolution_profile="3840x2160" quality_profile="Very high quality"', ""))
            compare(a, no_profiles, "explicit still profile names", channels)
            no_blur = field_control("omitted-post-blur", text.replace(' post_blur_radius="0" post_blur_fade="0.77" post_blur_falloff="1.8"', ""))
            compare(a, no_blur, "disabled post blur", channels)
            blur_radius = 3
            active_blur = field_control("active-post-blur", text.replace(
                'post_blur_radius="0"', f'post_blur_radius="{blur_radius}"'),
                hits_per_sample=(2 * blur_radius + 1) ** 2)
            record["runs"]["active-post-blur"]["hits_per_sample"] = (2 * blur_radius + 1) ** 2
            if a[0] == active_blur[0] or a[1] == active_blur[1]:
                raise oracle.OracleError("active post blur must change the raster and RGB")
            print(f"{name}: profile names and disabled post blur match omission; active blur changes raster and RGB", flush=True)
            none_only = field_control("denoiser-none-only", text.replace(
                ' ai_post_denoiser_only_for_cpu="1" post_optix_denoiser_blend="0.11111"', ""))
            compare(a, none_only, f"{name} disabled denoiser companion fields", channels)
            print(f"{name}: disabled denoiser companion fields match omission", flush=True)
            if host["system"] == "Linux":
                selector = ' ai_post_denoiser="NONE"'
                if text.count(selector) != 1:
                    raise oracle.OracleError("expected one explicit denoiser selector")
                for label, replacement in (("optix", ' ai_post_denoiser="OPTIX"'),
                                           ("oidn", ' ai_post_denoiser="OIDN"'),
                                           ("default", "")):
                    label = f"linux-denoiser-{label}"
                    path = work / f"{name}-{label}.flame"
                    path.write_text(text.replace(selector, replacement), encoding="utf-8")
                    reference = run(label, QUALITY, source_flame=path, corpus=True)
                    compare(a, reference, label + " Java fallback", channels)
                    prefix = work / f"{name}-rust-{label}"
                    subprocess.run([
                        str(capture_bin), str(path), str(prefix),
                        str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS), "--corpus",
                    ], check=True, timeout=120)
                    compare(reference, read_capture(prefix, QUALITY, layers, oversample, radius, channels), label, channels)
                    record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                    print(f"{name}: {label} matches Java NONE raster and RGB", flush=True)
                extra_conditionals["linux-denoiser-fallbacks"] = "passed"
            else:
                extra_conditionals["linux-denoiser-fallbacks"] = "not_applicable"
                print(f"{name}: denoiser fallback controls not applicable outside Linux", flush=True)
            omitted = field_control("omitted-defaults", text.replace(
                ' smooth_gradient="0" saturation="1.0" estimator_enabled="0"', ""))
            compare(a, omitted, f"{name} explicit versus omitted", channels)
            print(f"{name}: explicit and omitted defaults match exactly", flush=True)
            saturated = field_control("active-saturation", text.replace('saturation="1.0"', 'saturation="0.5"'))
            if saturated[0] != a[0] or saturated[1] == a[1]:
                raise oracle.OracleError(f"{name}: active saturation must change only RGB")
            prefix = work / "neutral-fields-rust-low-saturation"
            subprocess.run([
                str(capture_bin), str(work / "neutral-fields-active-saturation.flame"),
                str(prefix), str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS),
            ], check=True, timeout=120)
            compare(saturated, read_capture(prefix, QUALITY, layers, oversample, radius, channels,
                    expected_border=expected_border), "Rust low saturation RGB", channels)
            print(f"{name}: Rust low saturation matches Java raster and RGB", flush=True)
            smooth = field_control("active-gradient", text.replace('smooth_gradient="0"', 'smooth_gradient="1"'))
            if smooth[0] == a[0]:
                raise oracle.OracleError(f"{name}: smooth gradient must change the raster")
            estimator = field_control("active-estimator-flag", text.replace('estimator_enabled="0"', 'estimator_enabled="1"'))
            compare(a, estimator, f"{name} estimator flag under forced DE radius zero", channels)
            print(f"{name}: active saturation changes RGB; smooth gradient changes bins; estimator flag has no effect under forced DE radius zero", flush=True)
        b = run("b", QUALITY)
        if a[0] != b[0]:
            raise oracle.OracleError(f"{name}: independent Java padded rasters differ")
        if a[1] != b[1]:
            raise oracle.OracleError(f"{name}: independent Java decoded RGB differs")
        bins = (len(a[0]) - 8) // 16
        print(f"{name}: {bins:,} bins and {WIDTH * HEIGHT:,} {pixel_format.upper()} pixels match across JVMs "
              f"({a[2]:,} hits / {a[3]:,} budget)", flush=True)
        if name == "adaptive-mitchell":
            text = scene.read_text(encoding="utf-8")
            mixer = ' mixer_mode="OFF"'
            if text.count(mixer) != 1:
                raise oracle.OracleError("expected one disabled mixer attribute")
            for label, replacement in (
                ("omitted-mixer", ""),
                ("active-mixer", ' mixer_mode="BRIGHTNESS" mixer_rr_curve_interpolation="LINEAR"'
                 ' mixer_rr_curve_point_count="2" mixer_rr_curve_x0="0" mixer_rr_curve_y0="0"'
                 ' mixer_rr_curve_x1="255" mixer_rr_curve_y1="64"'),
            ):
                path = work / f"{name}-{label}.flame"
                path.write_text(text.replace(mixer, replacement), encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if label == "omitted-mixer":
                    compare(a, control, label, channels)
                elif a[0] != control[0] or a[1] == control[1]:
                    raise oracle.OracleError("active brightness mixer must change RGB only")
            print(f"{name}: disabled mixer matches omission; active brightness mixer changes RGB only", flush=True)
            for label, modified in (
                ("omitted-post-symmetry", re.sub(r' post_symmetry_\w+="[^"]*"', "", text)),
                ("active-post-symmetry", text.replace('post_symmetry_type="NONE"', 'post_symmetry_type="POINT"')),
            ):
                if modified == text:
                    raise oracle.OracleError(f"{label}: control did not modify the fixture")
                path = work / f"{name}-{label}.flame"
                path.write_text(modified, encoding="utf-8")
                # Java POINT emits the original plus one projection per rotation.
                copies = 1
                if label == "active-post-symmetry":
                    order = re.search(r' post_symmetry_order="(\d+)"', modified)
                    if order is None or int(order[1]) <= 1:
                        raise oracle.OracleError("POINT control needs a symmetry order above one")
                    copies += min(int(order[1]), 64)
                control = run(label, QUALITY, source_flame=path, hits_per_sample=copies)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if label == "omitted-post-symmetry":
                    compare(a, control, label, channels)
                elif a[0] == control[0] or a[1] == control[1]:
                    raise oracle.OracleError("active POINT symmetry must change raster and RGB")
            print(f"{name}: disabled and omitted symmetry match; POINT changes bins and pixels", flush=True)
            for label, old, new in (
                ("omitted-obsolete-fields",
                 ' shading_shading="PSEUDO3D" sample_jittering="1" estimator_kernel="GAUSSIAN" post_noise_filter="1" post_noise_filter_threshold="0.35" meta_info_uuid="12345678-1234-1234-1234-123456789abc"', ""),
                ("default-indicator", ' filter_indicator="0"', ""),
                ("active-indicator", 'filter_indicator="0"', 'filter_indicator="1"'),
                ("omitted-color-oversample", ' color_oversample="3"', ""),
                ("legacy-color-oversample-one", 'color_oversample="3"', 'color_oversample="1"'),
            ):
                if text.count(old) != 1:
                    raise oracle.OracleError(f"{label}: expected one fixture attribute")
                modified = text.replace(old, new)
                path = work / f"{name}-{label}.flame"
                path.write_text(modified, encoding="utf-8")
                control = run(label, QUALITY, source_flame=path)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                if label != "active-indicator":
                    compare(a, control, label, channels)
                elif a[0] != control[0] or a[1] == control[1]:
                    raise oracle.OracleError("active filter indicator must change RGB without changing bins")
            print(f"{name}: obsolete flame fields and color oversampling are inert; active indicator changes only RGB", flush=True)
            fixed = work / "adaptive-fixed.flame"
            fixed.write_text(scene.read_text(encoding="utf-8").replace(
                'filter_kernel="MITCHELL_SINEPOW" filter_type="ADAPTIVE"',
                'filter_kernel="MITCHELL_SMOOTH" filter_type="GLOBAL_SHARPENING"',
            ), encoding="utf-8")
            control = run("fixed-filter", QUALITY, source_flame=fixed, expected_kernel="MITCHELL_SMOOTH")
            if a[0] != control[0] or a[1] == control[1]:
                raise oracle.OracleError("adaptive-mitchell: fixed control must preserve bins and change RGB")
            different = sum(a[1][i:i + 3] != control[1][i:i + 3] for i in range(0, len(a[1]), 3))
            record["fixed_control_sha256"] = oracle.sha256_file(fixed)
            print(f"{name}: fixed control preserves all {bins:,} bins and changes {different:,} RGB pixels", flush=True)
            # Cold-vs-warm filter-cache isolation check: run a same-key non-ADAPTIVE
            # capture (same MITCHELL_SINEPOW, oversample=2, filter=1.0) on a dedicated
            # single-worker server pool, then render adaptive-mitchell on that SAME warm
            # JVM and prove byte-identical output vs a fresh single-shot cold JVM.
            same_key_global = work / "adaptive-same-key-global.flame"
            same_key_global.write_text(scene.read_text(encoding="utf-8").replace(
                'filter_type="ADAPTIVE"',
                'filter_type="GLOBAL_SHARPENING"',
            ), encoding="utf-8")
            (work / "adaptive-iso").mkdir(exist_ok=True)
            with _JavaProbePool(jdk["java"], runtime_cp, work / "adaptive-iso", max_per_slot=1) as iso_pool:
                iso_args = [str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS),
                            str(layers), str(oversample), str(radius), kernel, str(channels == 4).lower()]
                iso_pool.run([str(same_key_global), str(work / "adaptive-iso-warm"), *iso_args], slot="a")
                iso_pool.run([str(scene), str(work / "adaptive-iso-after"), *iso_args], slot="a")
                iso_pool.run_single([str(scene), str(work / "adaptive-iso-cold"), *iso_args])
            warm_after = read_capture(work / "adaptive-iso-after", QUALITY, layers, oversample, radius, channels)
            cold_fresh = read_capture(work / "adaptive-iso-cold", QUALITY, layers, oversample, radius, channels)
            compare(cold_fresh, warm_after, f"{name} cold-vs-warm filter cache isolation", channels)
            compare(cold_fresh, a, f"{name} cold-vs-pool", channels)
            print(f"{name}: warm server JVM after same-key GLOBAL_SHARPENING matches fresh cold JVM byte-for-byte", flush=True)
        if name == "tone-controls":
            for key, value in (("contrast", "1.63"), ("vibrancy", "0.61"), ("low_density_brightness", "1.37")):
                control_flame = work / f"tone-default-{key}.flame"
                control_flame.write_text(scene.read_text(encoding="utf-8").replace(f' {key}="{value}"', ""), encoding="utf-8")
                control = run(f"default-{key}", QUALITY, source_flame=control_flame)
                if a[0] != control[0] or a[1] == control[1]:
                    raise oracle.OracleError(f"{name}: default {key} must preserve bins and change RGB")
                different = sum(a[1][i:i + 3] != control[1][i:i + 3] for i in range(0, len(a[1]), 3))
                record["runs"][f"default-{key}"]["input_sha256"] = oracle.sha256_file(control_flame)
                print(f"{name}: default {key} preserves all {bins:,} bins and changes {different:,} RGB pixels", flush=True)
        if name == "solid-background-rgba":
            text = scene.read_text(encoding="utf-8")
            neutral = text.replace(' saturation="1.23"', "")
            if text == neutral:
                raise oracle.OracleError("missing RGBA saturation setting")
            path = work / "solid-background-rgba-neutral-saturation.flame"
            path.write_text(neutral, encoding="utf-8")
            control = run("neutral-saturation", QUALITY, source_flame=path)
            record["runs"]["neutral-saturation"]["input_sha256"] = oracle.sha256_file(path)
            if a[0] != control[0] or a[1] == control[1] or a[1][3::4] != control[1][3::4]:
                raise oracle.OracleError("saturation must change RGB without changing raster or alpha")
            if not any(a[1][i + 3] == 0 and a[1][i:i + 3] != control[1][i:i + 3]
                       for i in range(0, len(a[1]), 4)):
                raise oracle.OracleError("saturation must also affect background-only pixels")
            print(f"{name}: saturation changes RGB, including background, but not raster or alpha", flush=True)
            if text.count(' gamma="4.0"') != 1 or text.count(' gamma_threshold="0.04"') != 1:
                raise oracle.OracleError("expected one positive gamma and gamma threshold")
            outputs = [a[1]]
            for label, zero_gamma, zero_threshold in (("zero-gamma", True, False),
                                                       ("zero-threshold", False, True),
                                                       ("both-zero", True, True)):
                variant = text
                if zero_gamma:
                    variant = variant.replace(' gamma="4.0"', ' gamma="0"')
                if zero_threshold:
                    variant = variant.replace(' gamma_threshold="0.04"', ' gamma_threshold="0"')
                path = work / f"{name}-{label}.flame"
                path.write_text(variant, encoding="utf-8")
                reference = run(label, QUALITY, source_flame=path)
                if reference[0] != a[0] or reference[1] in outputs:
                    raise oracle.OracleError(f"{label}: expected distinct RGBA with unchanged raster")
                outputs.append(reference[1])
                prefix = work / f"{name}-rust-{label}"
                subprocess.run([
                    str(capture_bin), str(path), str(prefix),
                    str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(AA_AMOUNT), str(AA_RADIUS),
                ], check=True, timeout=120)
                compare(reference, read_capture(prefix, QUALITY, layers, oversample, radius, channels), label, channels)
                record["runs"][label]["input_sha256"] = oracle.sha256_file(path)
                print(f"{name}: {label} changes RGBA without changing the raster; Rust matches Java", flush=True)
        if name == "transparent-alpha":
            default = work / "default-opacity.flame"
            default.write_text(scene.read_text(encoding="utf-8").replace(' fg_opacity="0.62"', ""), encoding="utf-8")
            control = run("default-opacity", QUALITY, source_flame=default)
            record["runs"]["default-opacity"]["input_sha256"] = oracle.sha256_file(default)
            same_rgb = all(a[1][i:i + 3] == control[1][i:i + 3] for i in range(0, len(a[1]), 4))
            different = sum(x != y for x, y in zip(a[1][3::4], control[1][3::4]))
            if control[0] != a[0] or not same_rgb or not different:
                raise oracle.OracleError(f"{name}: default opacity must change only alpha")
            print(f"{name}: default opacity preserves {bins:,} bins and RGB; changes {different:,} alpha values", flush=True)
        if image_backdrop:
            control_flame = scene.parent / "without-image.flame"
            control_flame.write_text(scene.read_text(encoding="utf-8").replace(' background_image="backdrop.png"', ""), encoding="utf-8")
            control = run("without-image", QUALITY, source_flame=control_flame)
            record["runs"]["without-image"]["input_sha256"] = oracle.sha256_file(control_flame)
            if control[0] != a[0] or control[1][3::4] != a[1][3::4] or control[1] == a[1]:
                raise oracle.OracleError(f"{name}: removing the image must change only RGB")
            print(f"{name}: removing the image changes RGB but preserves all {bins:,} bins and alpha", flush=True)
        if name.startswith(("solid-background", "gradient-")):
            black = work / f"{name}-black.flame"
            source = scene.read_text(encoding="utf-8")
            if name.startswith("gradient-"):
                source = source.replace('background_type="GRADIENT_2X2_C"', 'background_type="SINGLE_COLOR"').replace(
                    'background_type="GRADIENT_2X2"', 'background_type="SINGLE_COLOR"')
            else:
                source = source.replace('background="0.2 0.51 0.9"', 'background="0 0 0"')
            black.write_text(source, encoding="utf-8")
            control = run("black-background", QUALITY, source_flame=black)
            record["runs"]["black-background"]["input_sha256"] = oracle.sha256_file(black)
            if control[0] != a[0] or control[1] == a[1]:
                raise oracle.OracleError(f"{name}: black control must preserve bins and change RGB")
            if channels == 4 and control[1][3::4] != a[1][3::4]:
                raise oracle.OracleError(f"{name}: black control changed alpha")
            print(f"{name}: black control preserves all {bins:,} bins and changes RGB", flush=True)
        changed = run("budget-control", QUALITY + 1)
        if changed[0] == a[0] or changed[2] <= a[2]:
            raise oracle.OracleError(f"{name}: extra sample budget did not increase raster hits")
        print(f"{name}: budget control {a[3]:,} -> {changed[3]:,} changed the raster "
              f"({a[2]:,} -> {changed[2]:,} hits)", flush=True)
        disabled = run("no-aa", QUALITY, 0.0)
        aa_modes = [("no-aa", 0.0, AA_RADIUS, disabled), ("aa", AA_AMOUNT, AA_RADIUS, a)]
        if name == "adaptive-mitchell":
            document = run("document-aa", QUALITY, "document", aa_radius="document")
            if document[0] in (disabled[0], a[0]) or document[1] in (disabled[1], a[1]):
                raise oracle.OracleError("document antialias must differ from both request overrides")
            aa_modes.append(("document-aa", "document", "document", document))
        if name == "TINA0010":
            document = run("default-document-aa", QUALITY, "document", aa_radius="document")
            compare(a, document, "omitted document antialias vs fixed defaults", channels)
            aa_modes.append(("default-document-aa", "document", "document", document))
        for mode, amount, request_radius, reference in aa_modes:
            prefix = work / f"{name}-rust-{mode}"
            subprocess.run([
                str(capture_bin), str(scene), str(prefix),
                str(WIDTH), str(HEIGHT), str(QUALITY), str(SEED), str(amount), str(request_radius),
                *(["--corpus"] if name.startswith("fallback-gradient-map") or name in ("point-symmetry", "motion-packets") else []),
            ], check=True, timeout=120)
            candidate = read_capture(prefix, QUALITY, layers, oversample, radius, channels,
                                     hits_per_sample=6 if name in ("point-symmetry", "motion-packets") else 1, expected_border=expected_border)
            compare(reference, candidate, f"{name} {mode}", channels)
            record["runs"][f"rust-{mode}"] = {
                "quality": QUALITY, "hits": candidate[2], "sample_budget": candidate[3],
                "antialias_amount": amount, "antialias_radius": request_radius,
                **{suffix + "_sha256": oracle.sha256_file(prefix.with_suffix("." + suffix))
                   for suffix in ("raster", pixel_format)},
            }
            print(f"{name} {mode}: Rust matches Java in {bins:,} bins and {WIDTH * HEIGHT:,} {pixel_format.upper()} pixels", flush=True)
        return name, record, extra_conditionals

    _scene_results = _run_pool(
        [(n, lambda n=n, s=s: _run_scene(n, s)) for n, s in scenes.items()],
        workers,
        on_abort=probe_pool.close,
    )
    for n in scenes:
        _, record, extra_conditionals = _scene_results[n]
        provenance["scenes"][n] = record
        provenance["conditional_checks"].update(extra_conditionals)
        if n in ("complex-branches", "pre-waves22", "bipolar-ejulia", "fallback-gradient-map"):
            provenance["conditional_checks"][n] = "passed"
    if linux_x86_64:
        _aux_tasks = [
            ("background_cellular", lambda: check_background_cellular(probe_pool, work, capture_bin)),
            ("background_spacefold", lambda: check_background_cellular(probe_pool, work, capture_bin, spacefold=True)),
            ("null_chaos", lambda: check_null_chaos(jdk["java"], runtime_cp, work, capture_bin)),
            ("layered_null_chaos", lambda: check_null_chaos(jdk["java"], runtime_cp, work, capture_bin, layered=True)),
            ("ordinary_generalization", lambda: check_ordinary_generalization(probe_pool, work, capture_bin)),
            ("indexed_and_nblur", lambda: check_indexed_and_nblur(probe_pool, work, capture_bin)),
            ("ordinary_dof_and_vars", lambda: check_ordinary_dof_and_vars(probe_pool, work, capture_bin)),
            ("pr3_legacy_smartcrop_ztrio", lambda: check_pr3_legacy_smartcrop_ztrio(probe_pool, work, capture_bin)),
            ("pr4_compact_vars", lambda: check_pr4_compact_vars(probe_pool, work, capture_bin)),
            ("pr5_post_pre_julia_complex", lambda: check_pr5_post_pre_julia_complex(probe_pool, work, capture_bin)),
            ("pr2_quick_wins", lambda: check_pr2_quick_wins(probe_pool, work, capture_bin)),
            ("pr3_cluster_a", lambda: check_pr3_cluster_a(probe_pool, work, capture_bin)),
            ("pr4_cluster_b", lambda: check_pr4_cluster_b(probe_pool, work, capture_bin)),
            ("o4_pr1_falloff_family", lambda: check_o4_pr1_falloff_family(probe_pool, work, capture_bin)),
            ("o4_pr2_procedural_3d_cluster", lambda: check_o4_pr2_procedural_3d_cluster(probe_pool, work, capture_bin)),
            ("o4_pr3_weighting_fields", lambda: check_o4_pr3_weighting_fields(probe_pool, work, capture_bin)),
            ("o3_pr3_parity_1800", lambda: check_o3_pr3_parity_1800(probe_pool, work, capture_bin)),
            ("v2_pr3_parity_2150", lambda: check_v2_pr3_parity_2150(probe_pool, work, capture_bin)),
            ("v3_pr3_parity_2300", lambda: check_v3_pr3_parity_2300(probe_pool, work, capture_bin)),
            ("v4_pr1_parity_2450", lambda: check_v4_pr1_parity_2450(probe_pool, work, capture_bin)),
        ]
        _aux_results = _run_pool(_aux_tasks, workers, on_abort=probe_pool.close)
        for _k, _ in _aux_tasks:
            provenance[_k] = _aux_results[_k]
        provenance["solid_waves22"] = check_solid(jdk, runtime_cp, work, export, rust_bins, probe_pool, workers)
    else:
        provenance["solid_waves22"] = {"status": "not_applicable"}
        print("solid-waves22: Java-only check scoped to Linux x86-64", flush=True)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", nargs="?", type=Path, help="clean pinned JWildfire checkout")
    parser.add_argument("--cpu-only", action="store_true", help="run only the public explicit CPU witness")
    args = parser.parse_args()
    try:
        check(args.source, cpu_only=args.cpu_only)
    except (oracle.OracleError, OSError, subprocess.SubprocessError) as exc:
        parser.exit(1, f"check-whole-render: {exc}\n")
