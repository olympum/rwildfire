"""Capture a deterministic CPU scene trace from the pinned Java source."""

import argparse
import concurrent.futures
import json
import os
import platform
import re
import shutil
import signal
from pathlib import Path
import struct
import subprocess
import tempfile
import threading
import time

import oracle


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


def _run_pool(tasks, workers):
    """Execute callables concurrently, terminating active children promptly on failure or interrupt."""
    results = {}
    pool = concurrent.futures.ThreadPoolExecutor(max_workers=workers)
    try:
        fut_to_key = {pool.submit(fn): key for key, fn in tasks}
        for fut in concurrent.futures.as_completed(fut_to_key):
            results[fut_to_key[fut]] = fut.result()
    except BaseException:
        _TRACKER.abort_all()
        pool.shutdown(wait=True, cancel_futures=True)
        raise
    pool.shutdown(wait=True)
    return results


def _build_cpu_examples(work, examples, *, release=False):
    cmd = ["cargo", "build", "--locked", "--message-format=json-render-diagnostics", "-p", "rwildfire-cpu"]
    if release:
        cmd.append("--release")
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
    bin_dir = (work / ("bin-release" if release else "bin-debug")).resolve()
    bin_dir.mkdir(exist_ok=True)
    copied = {}
    for name, src in found.items():
        dst = bin_dir / src.name
        shutil.copy2(src, dst)
        copied[name] = dst
    return copied


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", nargs="?", type=Path, help="clean pinned checkout; defaults to the prepared export")
    parser.add_argument("--quality-500", action="store_true", help="compare the six original quality-500 TINA renders instead of the standard images")
    args = parser.parse_args()
    try:
        capture(args.source, args.quality_500)
    except (oracle.OracleError, OSError, subprocess.SubprocessError) as exc:
        parser.exit(1, f"check-cpu-scene: {exc}\n")


def compare_padded_rasters(reference, candidate, name, layout):
    width, height = layout[0] + 4, layout[1] + 4
    bins = width * height
    header = struct.pack(">III", *layout)
    if any(len(data) != len(header) + 16 * bins or not data.startswith(header)
           for data in (reference, candidate)):
        raise oracle.OracleError(f"invalid {name} padded raster dimensions, quality or length")
    if candidate != reference:
        for offset in range(len(header), len(reference), 16):
            if reference[offset:offset + 16] != candidate[offset:offset + 16]:
                y, x = divmod((offset - len(header)) // 16, width)
                java = struct.unpack_from(">Ifff", reference, offset)
                rust = struct.unpack_from(">Ifff", candidate, offset)
                raise oracle.OracleError(f"padded raster mismatch at ({x}, {y}): Java {java}; Rust {rust}")
    hits = sum(count for count, *_ in struct.iter_unpack(">Ifff", memoryview(reference)[12:]))
    budget = bins * layout[2]
    if not 0 < hits <= budget:
        raise oracle.OracleError(f"invalid accumulated hit count: {hits} for {budget} samples")
    print(f"{name}: {bins:,} padded bins match bit-for-bit ({hits:,} hits, {budget:,} sample budget)", flush=True)


def check_noise_probe(jdk, runtime_cp, work, key, probe, example_bin, class_name):
    traces = []
    for tag in ("a", "b"):
        trace = work / f"{key}-{tag}.bin"
        probe_home = work / f"{key}-{tag}.home"
        probe_home.mkdir()
        with trace.open("wb") as stdout:
            _run_cmd([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={probe_home}",
                      "-cp", runtime_cp, class_name], stdout=stdout,
                     cwd=oracle.ROOT, check=True, timeout=30)
        traces.append(trace)
    if traces[0].read_bytes() != traces[1].read_bytes():
        raise oracle.OracleError(f"{key} trace differs across fresh JVMs")
    _run_cmd([str(example_bin), str(traces[0])], cwd=oracle.ROOT, check=True, timeout=120)
    mutant = work / f"{key}-mutant.bin"
    data = bytearray(traces[0].read_bytes())
    data[-1] ^= 1
    mutant.write_bytes(data)
    rejected = _run_cmd([str(example_bin), str(mutant)],
                        cwd=oracle.ROOT, capture_output=True, text=True, timeout=120)
    if rejected.returncode == 0:
        raise oracle.OracleError(f"{key} one-bit mutant was accepted")
    if "row 16383" not in rejected.stderr:
        raise oracle.OracleError(
            f"{key} mutant failed without naming the changed row: {rejected.stderr[-1000:]}")
    return {
        "probe_sha256": oracle.sha256_file(probe),
        "trace_sha256": [oracle.sha256_file(path) for path in traces],
        "mutant_rejected": True,
    }


def capture(source, quality_500):
    info = oracle.resolve_source(source)
    export = oracle.CACHE / info["export"]
    jdk = oracle.resolve_toolchain()
    artifacts = oracle.ROOT / "artifacts"
    artifacts.mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix="cpu-scene.", dir=artifacts))
    classes = work / "classes"
    classes.mkdir()
    workers = _worker_count()
    print(f"check-cpu-scene: artifacts={work} workers={workers}", flush=True)
    probe = oracle.ROOT / "oracle/SceneV1Probe.java"
    image_probe = oracle.ROOT / "oracle/ImageV1Probe.java"
    raster_probe = oracle.ROOT / "oracle/PaddedRasterProbe.java"
    trig_probe = oracle.ROOT / "oracle/TrigProbe.java"
    pow_probe = oracle.ROOT / "oracle/JuliaPowProbe.java"
    log_probe = oracle.ROOT / "oracle/JitterLogProbe.java"
    ejulia_probe = oracle.ROOT / "oracle/EJuliaMathProbe.java"
    fast_shadow_probe = oracle.ROOT / "oracle/FastShadowProbe.java"
    solid_camera_probe = oracle.ROOT / "oracle/SolidCameraProbe.java"
    half_power_probe = oracle.ROOT / "oracle/FocusHalfPowerProbe.java"
    solid_plot_probe = oracle.ROOT / "oracle/SolidPlotProbe.java"
    attractor_probe = oracle.ROOT / "oracle/StrangeAttractorProbe.java"
    solid_ao_probe = oracle.ROOT / "oracle/SolidAoProbe.java"
    solid_geometry_probe = oracle.ROOT / "oracle/SolidGeometryProbe.java"
    cubic_probe = oracle.ROOT / "oracle/CubicNoiseProbe.java"
    cellular_probe = oracle.ROOT / "oracle/CellularNoiseProbe.java"
    simplex_probe = oracle.ROOT / "oracle/SimplexNoiseProbe.java"
    value_probe = oracle.ROOT / "oracle/ValueNoiseProbe.java"
    perlin_probe = oracle.ROOT / "oracle/PerlinNoiseProbe.java"
    cp = oracle.classpath(export)
    host = {"system": platform.system(), "machine": platform.machine()}
    linux_x86_64 = (host["system"], host["machine"]) == ("Linux", "x86_64")

    debug_examples = [
        "check_java_trig",
        "check_java_julia_pow",
        "check_java_ejulia_math",
        "check_java_simplex_noise",
        "check_java_cellular_noise",
        "check_java_cubic_noise",
        "check_java_value_noise",
        "check_java_perlin_noise",
        "check_java_solid_geometry",
        "check_java_scene",
    ]
    if linux_x86_64:
        debug_examples.extend([
            "check_java_solid_ao",
            "check_java_fast_shadows",
            "check_java_focus_half_power",
            "check_java_solid_camera",
            "check_java_solid_plot",
            "check_java_strange_attractor",
            "check_java_jitter_log",
        ])

    def _compile_java():
        _run_cmd([
            jdk["javac"], "-encoding", "ISO-8859-1", "-proc:none", "-cp", cp,
            "-sourcepath", str(export / "src"), "-d", str(classes),
            str(probe), str(image_probe), str(raster_probe), str(trig_probe),
            str(pow_probe), str(log_probe), str(ejulia_probe), str(simplex_probe),
            str(cellular_probe), str(cubic_probe), str(value_probe), str(perlin_probe),
            str(solid_geometry_probe), str(solid_ao_probe), str(fast_shadow_probe),
            str(solid_camera_probe), str(half_power_probe), str(solid_plot_probe),
            str(attractor_probe),
        ], cwd=oracle.ROOT, check=True, timeout=600)

    def _build_rust():
        debug_bins = _build_cpu_examples(work, debug_examples, release=False)
        release_bins = _build_cpu_examples(work, ["check_java_image"], release=True)
        return debug_bins, release_bins["check_java_image"]

    # Overlap Java compilation with Cargo example builds (Cargo builds stay sequential with each other).
    prep = _run_pool([("javac", _compile_java), ("cargo", _build_rust)], min(2, workers))
    bins, image_bin = prep["cargo"]

    runtime_cp = os.pathsep.join((str(classes), str(export / "src"), str(export / "resources"), cp))
    provenance = {
        "platform": host, "conditional_checks": {},
        "upstream_commit": info["upstream_commit"],
        "source_tree": info["source_tree"],
        "source_digest_sha256": info["source_digest_sha256"],
        "java_version": jdk["java_version"],
        "javac_version": jdk["javac_version"],
        "probe_sha256": oracle.sha256_file(probe),
        "seed": 741103597,
        "parallel_workers": workers,
        "scenes": {},
    }

    def _run_stdout_probe(trace_name, class_name, example_name, probe_path, timeout=30):
        trace = work / trace_name
        probe_home = trace.with_suffix(".home")
        probe_home.mkdir()
        with trace.open("wb") as stdout:
            _run_cmd([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={probe_home}",
                      "-cp", runtime_cp, class_name], stdout=stdout,
                     cwd=oracle.ROOT, check=True, timeout=timeout)
        _run_cmd([str(bins[example_name]), str(trace)],
                 cwd=oracle.ROOT, check=True, timeout=120)
        return {"probe_sha256": oracle.sha256_file(probe_path),
                "trace_sha256": oracle.sha256_file(trace)}

    def _run_pair_probe(prefix_name, class_name, example_name, probe_path, label, *,
                        extra_args=(), timeout=30):
        traces = []
        for tag in ("a", "b"):
            trace = work / f"{prefix_name}-{tag}.bin"
            probe_home = work / f"{prefix_name}-{tag}.home"
            probe_home.mkdir()
            _run_cmd([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={probe_home}",
                      "-cp", runtime_cp, class_name, str(trace), *extra_args],
                     cwd=oracle.ROOT, check=True, timeout=timeout)
            traces.append(trace)
        if traces[0].read_bytes() != traces[1].read_bytes():
            raise oracle.OracleError(f"{label} differs across fresh JVMs")
        _run_cmd([str(bins[example_name]), str(traces[0]), *extra_args],
                 cwd=oracle.ROOT, check=True, timeout=120)
        return {"probe_sha256": oracle.sha256_file(probe_path),
                "trace_sha256": [oracle.sha256_file(p) for p in traces]}

    def _run_focus_half_power():
        power_traces = []
        for tag, flags in (("mixed", []), ("interpreted", ["-Xint"])):
            trace = work / f"focus-power-{tag}.bin"
            probe_home = work / f"focus-power-{tag}.home"
            probe_home.mkdir()
            _run_cmd([jdk["java"], *flags, "-Djava.awt.headless=true", f"-Duser.home={probe_home}",
                      "-cp", runtime_cp, "FocusHalfPowerProbe", str(trace)],
                     cwd=oracle.ROOT, check=True, timeout=120)
            power_traces.append(trace)
        if power_traces[0].read_bytes() != power_traces[1].read_bytes():
            raise oracle.OracleError("focus half-power differs across fresh JVMs")
        _run_cmd([str(bins["check_java_focus_half_power"]), str(power_traces[0])],
                 cwd=oracle.ROOT, check=True, timeout=120)
        return {"probe_sha256": oracle.sha256_file(half_power_probe),
                "trace_sha256": [oracle.sha256_file(p) for p in power_traces]}

    probe_tasks = [
        ("trig", lambda: _run_stdout_probe("trig.txt", "TrigProbe", "check_java_trig", trig_probe, 30)),
        ("julia_pow", lambda: _run_stdout_probe("julia-pow.txt", "JuliaPowProbe", "check_java_julia_pow", pow_probe, 60)),
        ("ejulia_math", lambda: _run_stdout_probe("ejulia-math.bin", "EJuliaMathProbe", "check_java_ejulia_math", ejulia_probe, 30)),
        ("simplex_noise", lambda: _run_stdout_probe("simplex-noise.bin", "SimplexNoiseProbe", "check_java_simplex_noise", simplex_probe, 30)),
        ("cellular_noise", lambda: _run_stdout_probe("cellular-noise.bin", "CellularNoiseProbe", "check_java_cellular_noise", cellular_probe, 30)),
        ("cubic_noise", lambda: _run_stdout_probe("cubic-noise.bin", "CubicNoiseProbe", "check_java_cubic_noise", cubic_probe, 30)),
        ("value_noise", lambda: check_noise_probe(jdk, runtime_cp, work, "value_noise", value_probe,
                                                  bins["check_java_value_noise"], "ValueNoiseProbe")),
        ("perlin_noise", lambda: check_noise_probe(jdk, runtime_cp, work, "perlin_noise", perlin_probe,
                                                   bins["check_java_perlin_noise"], "PerlinNoiseProbe")),
        ("solid_geometry", lambda: _run_pair_probe("solid-geometry", "SolidGeometryProbe", "check_java_solid_geometry",
                                                   solid_geometry_probe, "solid geometry trace", timeout=30)),
    ]
    if linux_x86_64:
        probe_tasks.extend([
            ("solid_ao", lambda: _run_pair_probe("solid-ao", "SolidAoProbe", "check_java_solid_ao",
                                                 solid_ao_probe, "solid AO trace", timeout=30)),
            ("fast_shadows", lambda: _run_pair_probe("fast-shadows", "FastShadowProbe", "check_java_fast_shadows",
                                                     fast_shadow_probe, "FAST shadow trace", timeout=30)),
            ("focus_half_power", _run_focus_half_power),
            ("solid_camera", lambda: _run_pair_probe("solid-camera", "SolidCameraProbe", "check_java_solid_camera",
                                                     solid_camera_probe, "solid camera traces", timeout=120)),
            ("solid_plot", lambda: _run_pair_probe("solid-plot", "SolidPlotProbe", "check_java_solid_plot",
                                                   solid_plot_probe, "solid plot traces", timeout=120)),
            ("strange_attractor", lambda: _run_pair_probe("strange-attractor", "StrangeAttractorProbe",
                                                          "check_java_strange_attractor", attractor_probe,
                                                          "strange attractor samples", extra_args=("0.1",), timeout=120)),
            ("jitter_log", lambda: {**_run_stdout_probe("jitter-log.bin", "JitterLogProbe",
                                                        "check_java_jitter_log", log_probe, 30),
                                    "status": "passed"}),
        ])
    probe_results = _run_pool(probe_tasks, workers)
    for key, _ in probe_tasks:
        provenance[key] = probe_results[key]
    if not linux_x86_64:
        for key in ("solid_ao", "fast_shadows", "solid_camera", "solid_plot", "strange_attractor"):
            provenance["conditional_checks"][key] = "not_applicable"
        provenance["jitter_log"] = {"status": "not_applicable"}
        print("Java Math.log: not applicable outside Linux x86-64", flush=True)

    names = ("TINA0010", "TINA0004", "TINA0006", "TINA0008", "TINA0011", "TINA0021", "TINA0009", "TINA0018", "TINA0013", "TINA0016", "TINA0003", "TINA0001", "TINA0007", "TINA0005", "TINA0015", "TINA0023", "TINA0025", "TINA0032", "TINA0002", "TINA0012", "TINA0017", "TINA0020", "TINA0022", "TINA0014", "TINA0019", "TINA0024", "TINA0026")
    powers = {"TINA0014": 2, "TINA0019": -3, "TINA0024": 5}
    inputs = work / "inputs"
    inputs.mkdir()
    scenes = {}
    for name in names:
        scene = export / "resources/flames" / (name + ".flame")
        if name in powers:
            original = scene.read_bytes()
            if b"julia3D_power=" in original:
                raise oracle.OracleError(f"{name}: expected omitted julia3D power")
            patched, count = re.subn(rb'( julia3D="[^"]+")',
                                     lambda match: match[0] + f' julia3D_power="{powers[name]}"'.encode(), original)
            if count != 1:
                raise oracle.OracleError(f"{name}: expected exactly one julia3D attribute")
            scene = inputs / scene.name
            scene.write_bytes(patched)
            provenance["scenes"][name] = {"original_sha256": oracle.sha256_file(export / "resources/flames" / scene.name),
                                           "pinned_julia3D_power": powers[name]}
        scenes[name] = scene
    synthetic = oracle.ROOT / "fixtures" / "ordered-variations.flame"
    singular = synthetic.with_name("zero-singular.flame")
    extras = [synthetic.with_name("fractional-preserve-z.flame")]
    if linux_x86_64:
        extras.append(synthetic.with_name("complex-branches.flame"))
    else:
        provenance["conditional_checks"]["complex-branches"] = "not_applicable"
        print("complex-branches coordinates: not applicable outside Linux x86-64", flush=True)
    scene_list = [*scenes.items(), (synthetic.stem, synthetic), (singular.stem, singular),
                  *((scene.stem, scene) for scene in extras)]

    def _run_scene_probe(name, scene):
        trace = work / (name + ".txt")
        scene_home = work / f"scene-{name}.home"
        scene_home.mkdir()
        with (work / (name + ".stdout")).open("wb") as stdout, (work / (name + ".stderr")).open("wb") as stderr:
            _run_cmd([
                jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={scene_home}",
                "-cp", runtime_cp, "SceneV1Probe", str(scene), str(trace),
                *(["orbit-only"] if scene == singular else []),
            ], cwd=oracle.ROOT, stdout=stdout, stderr=stderr, check=True, timeout=120)
        return {"input_sha256": oracle.sha256_file(scene), "trace_sha256": oracle.sha256_file(trace)}

    scene_results = _run_pool(
        [(name, lambda n=name, s=scene: _run_scene_probe(n, s)) for name, scene in scene_list],
        workers,
    )
    for name, _ in scene_list:
        provenance["scenes"].setdefault(name, {}).update(scene_results[name])
    _run_cmd([
        str(bins["check_java_scene"]), str(export), str(work), str(synthetic), *map(str, extras),
    ], cwd=oracle.ROOT, check=True, timeout=600)

    if linux_x86_64:
        provenance["conditional_checks"]["complex-branches"] = "passed"

    provenance["image"] = {"probe_sha256": oracle.sha256_file(image_probe),
                           "raster_probe_sha256": oracle.sha256_file(raster_probe)}
    standard_images = (
        ("TINA0010", (1014, 668, 100), "unfiltered"),
        ("TINA0010", (1014, 668, 100), "filtered"),
        ("TINA0011", (932, 662, 3), "filtered"),
        ("TINA0021", (932, 662, 100), "filtered"),
        ("TINA0009", (932, 662, 3), "filtered"),
        ("TINA0018", (932, 662, 3), "filtered"),
        ("TINA0013", (932, 662, 100), "filtered"),
        ("TINA0016", (932, 662, 3), "filtered"),
        ("TINA0003", (932, 662, 100), "filtered"),
        ("TINA0001", (932, 662, 100), "filtered"),
        ("TINA0007", (932, 662, 100), "filtered"),
        ("TINA0005", (932, 662, 3), "filtered"),
        ("TINA0015", (932, 662, 3), "filtered"),
        ("TINA0023", (932, 662, 100), "filtered"),
        ("TINA0025", (932, 662, 100), "filtered"),
        ("TINA0032", (932, 662, 3), "filtered"),
        ("TINA0002", (932, 662, 3), "filtered"),
        ("TINA0012", (932, 662, 100), "filtered"),
        ("TINA0017", (932, 662, 3), "filtered"),
        ("TINA0020", (932, 662, 100), "filtered"),
        ("TINA0022", (932, 662, 100), "filtered"),
        ("TINA0014", (932, 662, 100), "filtered"),
        ("TINA0019", (932, 662, 100), "filtered"),
        ("TINA0024", (932, 662, 100), "filtered"),
        ("TINA0026", (932, 662, 100), "filtered"),
        ("TINA0004", (932, 662, 3), "filtered"),
        ("TINA0006", (932, 662, 100), "filtered"),
        ("TINA0008", (1014, 668, 100), "filtered"),
    )
    high_images = tuple((f"TINA{i:04}", (932, 662, 500), "filtered")
                        for i in (27, 28, 29, 30, 31, 33))
    target_images = high_images if quality_500 else standard_images
    if quality_500:
        for name, _, _ in target_images:
            flame = export / "resources/flames" / (name + ".flame")
            provenance["scenes"][name] = {"input_sha256": oracle.sha256_file(flame)}
        cap_dir = work / "preview-cap-control"
        cap_dir.mkdir()
        first_flame = export / "resources/flames" / (high_images[0][0] + ".flame")
        capped = subprocess.run([str(image_bin), "filtered", str(first_flame), str(cap_dir), "500"],
                                cwd=oracle.ROOT, capture_output=True, text=True, timeout=60)
        if capped.returncode != 2 or "sample budget exceeds 200000000 iterations" not in capped.stderr:
            raise oracle.OracleError(f"preview cap control failed: {capped.returncode} {capped.stderr}")
        print("preview cap rejected a quality-500 render (200,000,000 iteration cap)", flush=True)

    for name, _, _ in target_images:
        (work / name).mkdir(exist_ok=True)

    def _run_image(name, layout, mode):
        flame = (export / "resources/flames" / (name + ".flame")) if quality_500 else scenes[name]
        started = time.monotonic()
        image = work / name / mode
        image.mkdir()
        img_home = image / "home"
        img_home.mkdir()
        java_cmd = [jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={img_home}", "-cp", runtime_cp]
        shade = [*java_cmd, "ImageV1Probe", str(flame)]
        print(f"{name} {mode} image:", flush=True)
        capture_mode = "quality-500" if quality_500 else mode
        _run_cmd([str(image_bin), capture_mode, str(flame), str(image), str(layout[2])],
                 cwd=oracle.ROOT, check=True, timeout=600)
        raster = str(image / "raster.bin")
        if mode == "filtered":
            reference = str(image / "java-raster.bin")
            _run_cmd([
                *java_cmd, "PaddedRasterProbe", str(flame), reference,
            ], cwd=oracle.ROOT, check=True, timeout=300 if quality_500 else 120)
            java_bins, rust_bins = Path(reference).read_bytes(), Path(raster).read_bytes()
            compare_padded_rasters(java_bins, rust_bins, name, layout)
            mutant_raster = bytearray(rust_bins)
            mutant_raster[15] ^= 1  # flip the low count bit in the first bin
            try:
                compare_padded_rasters(java_bins, mutant_raster, name, layout)
            except oracle.OracleError as exc:
                if not str(exc).startswith("padded raster mismatch at (0, 0):"):
                    raise
                print(f"raster negative control rejected: {exc}", flush=True)
            else:
                raise oracle.OracleError("one-bin raster mutation was accepted")
            raster = reference
        _run_cmd([*shade, raster, str(image / "java.png"), mode],
                 cwd=oracle.ROOT, check=True, timeout=120)
        _run_cmd([str(image_bin), "compare", str(image)], cwd=oracle.ROOT, check=True, timeout=120)
        control = "mutate"
        outputs = ["raster.bin", "java.png", "rust.png", "diff.png", "mutant-diff.png"]
        if mode == "filtered":
            _run_cmd([*shade, raster, str(image / "java-omitted.png"), "omit"],
                     cwd=oracle.ROOT, check=True, timeout=120)
            control = "omit"
            outputs[-1:] = ["java-raster.bin", "java-omitted.png", "omitted-diff.png"]
        mutant = _run_cmd([str(image_bin), control, str(image)], cwd=oracle.ROOT, timeout=120)
        if mutant.returncode != 1:
            raise oracle.OracleError(f"image {control} control exited {mutant.returncode}, expected 1")
        if quality_500:
            print(f"{name}: quality-500 comparison took {time.monotonic() - started:.1f}s", flush=True)
        return {out_name: oracle.sha256_file(image / out_name) for out_name in outputs}

    image_results = _run_pool(
        [((name, mode), lambda n=name, l=layout, m=mode: _run_image(n, l, m))
         for name, layout, mode in target_images],
        workers,
    )
    for name, _, mode in target_images:
        provenance["image"].setdefault(name, {})[mode] = image_results[(name, mode)]
    (work / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
