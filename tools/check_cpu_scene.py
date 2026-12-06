"""Capture a deterministic CPU scene trace from the pinned Java source."""

import argparse
import json
import os
import platform
import re
from pathlib import Path
import struct
import subprocess
import tempfile
import time

import oracle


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


def check_noise_probe(jdk, runtime_cp, work, key, probe, example, class_name, provenance):
    traces = []
    for tag in ("a", "b"):
        trace = work / f"{key}-{tag}.bin"
        with trace.open("wb") as stdout:
            subprocess.run([jdk["java"], "-cp", runtime_cp, class_name], stdout=stdout,
                           cwd=oracle.ROOT, check=True, timeout=30)
        traces.append(trace)
    if traces[0].read_bytes() != traces[1].read_bytes():
        raise oracle.OracleError(f"{key} trace differs across fresh JVMs")
    subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                    example, "--", str(traces[0])], cwd=oracle.ROOT, check=True, timeout=120)
    mutant = work / f"{key}-mutant.bin"
    data = bytearray(traces[0].read_bytes())
    data[-1] ^= 1
    mutant.write_bytes(data)
    rejected = subprocess.run(["cargo", "run", "--locked", "-q", "-p", "rwildfire-cpu",
                               "--example", example, "--", str(mutant)],
                              cwd=oracle.ROOT, capture_output=True, text=True, timeout=120)
    if rejected.returncode == 0:
        raise oracle.OracleError(f"{key} one-bit mutant was accepted")
    if "row 16383" not in rejected.stderr:
        raise oracle.OracleError(
            f"{key} mutant failed without naming the changed row: {rejected.stderr[-1000:]}")
    provenance[key] = {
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
    home = work / "home"
    classes.mkdir()
    home.mkdir()
    print(f"check-cpu-scene: artifacts={work}", flush=True)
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
    subprocess.run([
        jdk["javac"], "-encoding", "ISO-8859-1", "-proc:none", "-cp", cp,
        "-sourcepath", str(export / "src"), "-d", str(classes), str(probe), str(image_probe), str(raster_probe), str(trig_probe), str(pow_probe), str(log_probe), str(ejulia_probe), str(simplex_probe), str(cellular_probe), str(cubic_probe), str(value_probe), str(perlin_probe), str(solid_geometry_probe), str(solid_ao_probe), str(fast_shadow_probe), str(solid_camera_probe), str(half_power_probe), str(solid_plot_probe), str(attractor_probe),
    ], cwd=oracle.ROOT, check=True, timeout=600)
    runtime_cp = os.pathsep.join((str(classes), str(export / "src"), str(export / "resources"), cp))
    host = {"system": platform.system(), "machine": platform.machine()}
    linux_x86_64 = (host["system"], host["machine"]) == ("Linux", "x86_64")
    provenance = {
        "platform": host, "conditional_checks": {},
        "upstream_commit": info["upstream_commit"],
        "source_tree": info["source_tree"],
        "source_digest_sha256": info["source_digest_sha256"],
        "java_version": jdk["java_version"],
        "javac_version": jdk["javac_version"],
        "probe_sha256": oracle.sha256_file(probe),
        "seed": 741103597,
        "scenes": {},
    }
    trig_trace = work / "trig.txt"
    with trig_trace.open("wb") as stdout:
        subprocess.run([jdk["java"], "-cp", runtime_cp, "TrigProbe"], stdout=stdout,
                       cwd=oracle.ROOT, check=True, timeout=30)
    subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                    "check_java_trig", "--", str(trig_trace)],
                   cwd=oracle.ROOT, check=True, timeout=120)
    provenance["trig"] = {"probe_sha256": oracle.sha256_file(trig_probe),
                          "trace_sha256": oracle.sha256_file(trig_trace)}
    pow_trace = work / "julia-pow.txt"
    with pow_trace.open("wb") as stdout:
        subprocess.run([jdk["java"], "-cp", runtime_cp, "JuliaPowProbe"], stdout=stdout,
                       cwd=oracle.ROOT, check=True, timeout=60)
    subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                    "check_java_julia_pow", "--", str(pow_trace)],
                   cwd=oracle.ROOT, check=True, timeout=120)
    provenance["julia_pow"] = {"probe_sha256": oracle.sha256_file(pow_probe),
                               "trace_sha256": oracle.sha256_file(pow_trace)}
    ejulia_trace = work / "ejulia-math.bin"
    with ejulia_trace.open("wb") as stdout:
        subprocess.run([jdk["java"], "-cp", runtime_cp, "EJuliaMathProbe"], stdout=stdout,
                       cwd=oracle.ROOT, check=True, timeout=30)
    subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                    "check_java_ejulia_math", "--", str(ejulia_trace)],
                   cwd=oracle.ROOT, check=True, timeout=120)
    provenance["ejulia_math"] = {"probe_sha256": oracle.sha256_file(ejulia_probe),
                                 "trace_sha256": oracle.sha256_file(ejulia_trace)}
    simplex_trace = work / "simplex-noise.bin"
    with simplex_trace.open("wb") as stdout:
        subprocess.run([jdk["java"], "-cp", runtime_cp, "SimplexNoiseProbe"], stdout=stdout,
                       cwd=oracle.ROOT, check=True, timeout=30)
    subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                    "check_java_simplex_noise", "--", str(simplex_trace)],
                   cwd=oracle.ROOT, check=True, timeout=120)
    provenance["simplex_noise"] = {"probe_sha256": oracle.sha256_file(simplex_probe),
                                   "trace_sha256": oracle.sha256_file(simplex_trace)}
    cellular_trace = work / "cellular-noise.bin"
    with cellular_trace.open("wb") as stdout:
        subprocess.run([jdk["java"], "-cp", runtime_cp, "CellularNoiseProbe"], stdout=stdout,
                       cwd=oracle.ROOT, check=True, timeout=30)
    subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                    "check_java_cellular_noise", "--", str(cellular_trace)],
                   cwd=oracle.ROOT, check=True, timeout=120)
    provenance["cellular_noise"] = {"probe_sha256": oracle.sha256_file(cellular_probe),
                                    "trace_sha256": oracle.sha256_file(cellular_trace)}
    cubic_trace = work / "cubic-noise.bin"
    with cubic_trace.open("wb") as stdout:
        subprocess.run([jdk["java"], "-cp", runtime_cp, "CubicNoiseProbe"], stdout=stdout,
                       cwd=oracle.ROOT, check=True, timeout=30)
    subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                    "check_java_cubic_noise", "--", str(cubic_trace)],
                   cwd=oracle.ROOT, check=True, timeout=120)
    provenance["cubic_noise"] = {"probe_sha256": oracle.sha256_file(cubic_probe),
                                 "trace_sha256": oracle.sha256_file(cubic_trace)}
    check_noise_probe(jdk, runtime_cp, work, "value_noise", value_probe,
                      "check_java_value_noise", "ValueNoiseProbe", provenance)
    check_noise_probe(jdk, runtime_cp, work, "perlin_noise", perlin_probe,
                      "check_java_perlin_noise", "PerlinNoiseProbe", provenance)
    geometry_traces = []
    for tag in ("a", "b"):
        geometry_trace = work / f"solid-geometry-{tag}.bin"
        geometry_home = work / f"solid-geometry-{tag}.home"
        geometry_home.mkdir()
        subprocess.run([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={geometry_home}",
                        "-cp", runtime_cp, "SolidGeometryProbe", str(geometry_trace)],
                       cwd=oracle.ROOT, check=True, timeout=30)
        geometry_traces.append(geometry_trace)
    if geometry_traces[0].read_bytes() != geometry_traces[1].read_bytes():
        raise oracle.OracleError("solid geometry trace differs across fresh JVMs")
    subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                    "check_java_solid_geometry", "--", str(geometry_traces[0])],
                   cwd=oracle.ROOT, check=True, timeout=120)
    provenance["solid_geometry"] = {"probe_sha256": oracle.sha256_file(solid_geometry_probe),
                                    "trace_sha256": [oracle.sha256_file(p) for p in geometry_traces]}
    if linux_x86_64:
        ao_traces = []
        for tag in ("a", "b"):
            trace = work / f"solid-ao-{tag}.bin"
            ao_home = work / f"solid-ao-{tag}.home"
            ao_home.mkdir()
            subprocess.run([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={ao_home}",
                            "-cp", runtime_cp, "SolidAoProbe", str(trace)],
                           cwd=oracle.ROOT, check=True, timeout=30)
            ao_traces.append(trace)
        if ao_traces[0].read_bytes() != ao_traces[1].read_bytes():
            raise oracle.OracleError("solid AO trace differs across fresh JVMs")
        subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                        "check_java_solid_ao", "--", str(ao_traces[0])],
                       cwd=oracle.ROOT, check=True, timeout=120)
        provenance["solid_ao"] = {"probe_sha256": oracle.sha256_file(solid_ao_probe),
                                  "trace_sha256": [oracle.sha256_file(p) for p in ao_traces]}
    else:
        provenance["conditional_checks"]["solid_ao"] = "not_applicable"
    if linux_x86_64:
        shadow_traces = []
        for tag in ("a", "b"):
            trace = work / f"fast-shadows-{tag}.bin"
            shadow_home = work / f"fast-shadows-{tag}.home"
            shadow_home.mkdir()
            subprocess.run([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={shadow_home}",
                            "-cp", runtime_cp, "FastShadowProbe", str(trace)],
                           cwd=oracle.ROOT, check=True, timeout=30)
            shadow_traces.append(trace)
        if shadow_traces[0].read_bytes() != shadow_traces[1].read_bytes():
            raise oracle.OracleError("FAST shadow trace differs across fresh JVMs")
        subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                        "check_java_fast_shadows", "--", str(shadow_traces[0])],
                       cwd=oracle.ROOT, check=True, timeout=120)
        provenance["fast_shadows"] = {"probe_sha256": oracle.sha256_file(fast_shadow_probe),
                                     "trace_sha256": [oracle.sha256_file(p) for p in shadow_traces]}
    else:
        provenance["conditional_checks"]["fast_shadows"] = "not_applicable"
    if linux_x86_64:
        power_traces = []
        for tag, flags in (("mixed", []), ("interpreted", ["-Xint"])):
            trace = work / f"focus-power-{tag}.bin"
            subprocess.run([jdk["java"], *flags, "-cp", runtime_cp, "FocusHalfPowerProbe", str(trace)],
                           cwd=oracle.ROOT, check=True, timeout=120)
            power_traces.append(trace)
        if power_traces[0].read_bytes() != power_traces[1].read_bytes():
            raise oracle.OracleError("focus half-power differs across fresh JVMs")
        subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                        "check_java_focus_half_power", "--", str(power_traces[0])],
                       cwd=oracle.ROOT, check=True, timeout=120)
        provenance["focus_half_power"] = {"probe_sha256": oracle.sha256_file(half_power_probe),
                                         "trace_sha256": [oracle.sha256_file(p) for p in power_traces]}
        camera_traces = []
        for tag in ("a", "b"):
            trace = work / f"solid-camera-{tag}.bin"
            camera_home = trace.with_suffix(".home")
            camera_home.mkdir()
            subprocess.run([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={camera_home}",
                            "-cp", runtime_cp, "SolidCameraProbe", str(trace)],
                           cwd=oracle.ROOT, check=True, timeout=120)
            camera_traces.append(trace)
        if camera_traces[0].read_bytes() != camera_traces[1].read_bytes():
            raise oracle.OracleError("solid camera traces differ across fresh JVMs")
        subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                        "check_java_solid_camera", "--", str(camera_traces[0])],
                       cwd=oracle.ROOT, check=True, timeout=120)
        provenance["solid_camera"] = {"probe_sha256": oracle.sha256_file(solid_camera_probe),
                                      "trace_sha256": [oracle.sha256_file(p) for p in camera_traces]}
        plot_traces = []
        for tag in ("a", "b"):
            trace = work / f"solid-plot-{tag}.bin"
            plot_home = trace.with_suffix(".home")
            plot_home.mkdir()
            subprocess.run([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={plot_home}",
                            "-cp", runtime_cp, "SolidPlotProbe", str(trace)],
                           cwd=oracle.ROOT, check=True, timeout=120)
            plot_traces.append(trace)
        if plot_traces[0].read_bytes() != plot_traces[1].read_bytes():
            raise oracle.OracleError("solid plot traces differ across fresh JVMs")
        subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                        "check_java_solid_plot", "--", str(plot_traces[0])],
                       cwd=oracle.ROOT, check=True, timeout=120)
        provenance["solid_plot"] = {"probe_sha256": oracle.sha256_file(solid_plot_probe),
                                    "trace_sha256": [oracle.sha256_file(p) for p in plot_traces]}
    else:
        provenance["conditional_checks"]["solid_camera"] = "not_applicable"
        provenance["conditional_checks"]["solid_plot"] = "not_applicable"
    if linux_x86_64:
        traces = []
        for tag in ("a", "b"):
            trace = work / f"strange-attractor-{tag}.bin"
            home = trace.with_suffix(".home")
            home.mkdir()
            subprocess.run([jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={home}",
                            "-cp", runtime_cp, "StrangeAttractorProbe", str(trace), "0.1"],
                           cwd=oracle.ROOT, check=True, timeout=120)
            traces.append(trace)
        if traces[0].read_bytes() != traces[1].read_bytes():
            raise oracle.OracleError("strange attractor samples differ across fresh JVMs")
        subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                        "check_java_strange_attractor", "--", str(traces[0]), "0.1"],
                       cwd=oracle.ROOT, check=True, timeout=120)
        provenance["strange_attractor"] = {"probe_sha256": oracle.sha256_file(attractor_probe),
                                          "trace_sha256": [oracle.sha256_file(p) for p in traces]}
    else:
        provenance["conditional_checks"]["strange_attractor"] = "not_applicable"
    if linux_x86_64:
        log_trace = work / "jitter-log.bin"
        with log_trace.open("wb") as stdout:
            subprocess.run([jdk["java"], "-cp", runtime_cp, "JitterLogProbe"], stdout=stdout,
                           cwd=oracle.ROOT, check=True, timeout=30)
        subprocess.run(["cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example",
                        "check_java_jitter_log", "--", str(log_trace)],
                       cwd=oracle.ROOT, check=True, timeout=120)
        provenance["jitter_log"] = {"probe_sha256": oracle.sha256_file(log_probe),
                                    "trace_sha256": oracle.sha256_file(log_trace)}
        provenance["jitter_log"]["status"] = "passed"
    else:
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
    for name, scene in [*scenes.items(), (synthetic.stem, synthetic), (singular.stem, singular),
                        *((scene.stem, scene) for scene in extras)]:
        trace = work / (name + ".txt")
        with (work / (name + ".stdout")).open("wb") as stdout, (work / (name + ".stderr")).open("wb") as stderr:
            subprocess.run([
                jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={home}",
                "-cp", runtime_cp, "SceneV1Probe", str(scene), str(trace),
                *(["orbit-only"] if scene == singular else []),
            ], cwd=oracle.ROOT, stdout=stdout, stderr=stderr, check=True, timeout=120)
        provenance["scenes"].setdefault(name, {}).update(input_sha256=oracle.sha256_file(scene),
                                                       trace_sha256=oracle.sha256_file(trace))
    subprocess.run([
        "cargo", "run", "--locked", "-p", "rwildfire-cpu", "--example", "check_java_scene",
        "--", str(export), str(work), str(synthetic), *map(str, extras),
    ], cwd=oracle.ROOT, check=True, timeout=600)

    if linux_x86_64:
        provenance["conditional_checks"]["complex-branches"] = "passed"

    example = ["cargo", "run", "--release", "--locked", "-p", "rwildfire-cpu",
               "--example", "check_java_image", "--"]
    java = [jdk["java"], "-Djava.awt.headless=true", f"-Duser.home={home}", "-cp", runtime_cp]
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
    for name, layout, mode in high_images if quality_500 else standard_images:
        flame = (export / "resources/flames" / (name + ".flame")) if quality_500 else scenes[name]
        if quality_500:
            provenance["scenes"][name] = {"input_sha256": oracle.sha256_file(flame)}
        started = time.monotonic()
        provenance["image"].setdefault(name, {})
        shade = [*java, "ImageV1Probe", str(flame)]
        image = work / name / mode
        image.mkdir(parents=True)
        print(f"{name} {mode} image:", flush=True)
        if quality_500 and name == high_images[0][0]:
            capped = subprocess.run([*example, "filtered", str(flame), str(image), "500"],
                                    cwd=oracle.ROOT, capture_output=True, text=True, timeout=60)
            if capped.returncode != 2 or "sample budget exceeds 200000000 iterations" not in capped.stderr:
                raise oracle.OracleError(f"preview cap control failed: {capped.returncode} {capped.stderr}")
            print("preview cap rejected a quality-500 render (200,000,000 iteration cap)", flush=True)
        capture_mode = "quality-500" if quality_500 else mode
        subprocess.run([*example, capture_mode, str(flame), str(image), str(layout[2])],
                       cwd=oracle.ROOT, check=True, timeout=600)
        raster = str(image / "raster.bin")
        if mode == "filtered":
            reference = str(image / "java-raster.bin")
            subprocess.run([
                *java, "PaddedRasterProbe", str(flame), reference,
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
        subprocess.run([*shade, raster, str(image / "java.png"), mode],
                       cwd=oracle.ROOT, check=True, timeout=120)
        subprocess.run([*example, "compare", str(image)], cwd=oracle.ROOT, check=True, timeout=120)
        control = "mutate"
        outputs = ["raster.bin", "java.png", "rust.png", "diff.png", "mutant-diff.png"]
        if mode == "filtered":
            subprocess.run([*shade, raster, str(image / "java-omitted.png"), "omit"],
                           cwd=oracle.ROOT, check=True, timeout=120)
            control = "omit"
            outputs[-1:] = ["java-raster.bin", "java-omitted.png", "omitted-diff.png"]
        mutant = subprocess.run([*example, control, str(image)], cwd=oracle.ROOT, timeout=120)
        if mutant.returncode != 1:
            raise oracle.OracleError(f"image {control} control exited {mutant.returncode}, expected 1")
        provenance["image"][name][mode] = {name: oracle.sha256_file(image / name) for name in outputs}
        if quality_500:
            print(f"{name}: quality-500 comparison took {time.monotonic() - started:.1f}s", flush=True)
    (work / "provenance.json").write_text(json.dumps(provenance, indent=2) + "\n", encoding="utf-8")


if __name__ == "__main__":
    main()
