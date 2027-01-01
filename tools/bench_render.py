#!/usr/bin/env python3
"""Reproducible CPU renderer benchmark: Rust 1-thread vs N-thread vs pinned JWildfire 9.20.

Uses checked-in repository fixtures only (zero private corpus data).
Verifies both repeatability of Rust N-thread output and byte-for-byte parity between
Rust 1-thread and every measured run of pinned JWildfire 9.20 (timing only in-memory
renderFlame, excluding disk/PNG/raster I/O) when the local JWildfire cache is present.
"""

from __future__ import annotations

import argparse
import json
import os
import statistics
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "tools"))
import oracle  # noqa: E402

PREVIEW_SEED = "741103597"

DEFAULT_CASES = [
    ("ordinary-chaos", "fixtures/chaos-transitions.flame", 320, 240, 100, False),
    ("ordinary-waves22", "fixtures/waves22.flame", 320, 240, 100, False),
    ("solid-fast-waves22", "fixtures/solid-waves22.flame", 320, 240, 60, True),
    ("solid-smooth-waves22", "__synthetic_solid_smooth__", 320, 240, 60, True),
]


def resolve_case_path(rel_path: str, work: Path) -> Path:
    if rel_path == "__synthetic_solid_smooth__":
        dest = work / "solid-waves22-smooth.flame"
        if not dest.is_file():
            src = (ROOT / "fixtures/solid-waves22.flame").read_text(encoding="utf-8")
            dest.write_text(
                src.replace(
                    'sld_render_shadow_type="FAST"',
                    'sld_render_shadow_type="SMOOTH" sld_render_shadow_smooth_radius="1.5"',
                    1,
                ),
                encoding="utf-8",
            )
        return dest
    return ROOT / rel_path


def run_rust_bench(
    binary: Path,
    flame: Path,
    width: int,
    height: int,
    quality: int,
    threads: int,
    solid: bool,
    runs: int,
) -> dict:
    cmd = [
        str(binary),
        str(flame),
        str(width),
        str(height),
        str(quality),
        str(threads),
        "--runs",
        str(runs),
    ]
    if solid:
        cmd.append("--solid")
    out = subprocess.check_output(cmd, text=True, cwd=ROOT)
    return json.loads(out.strip())


def prepare_java_probe(work: Path) -> tuple[str, str] | None:
    if not (oracle.CACHE / "prepared.json").is_file():
        return None
    info = oracle.resolve_source(None)
    export = oracle.CACHE / info["export"]
    jdk = oracle.resolve_toolchain()
    classes = work / "probe-classes"
    classes.mkdir(parents=True, exist_ok=True)
    cp = oracle.classpath(export)
    subprocess.check_call(
        [
            jdk["javac"],
            "-encoding",
            "ISO-8859-1",
            "-proc:none",
            "-cp",
            cp,
            "-sourcepath",
            str(export / "src"),
            "-d",
            str(classes),
            str(ROOT / "oracle" / "BenchRenderProbe.java"),
        ],
        cwd=ROOT,
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
    )
    runtime_cp = os.pathsep.join(
        (str(classes), str(export / "src"), str(export / "resources"), cp)
    )
    return jdk["java"], runtime_cp


def run_java_bench_warm(
    java_bin: str,
    runtime_cp: str,
    work: Path,
    cases: list[tuple[str, str, int, int, int, bool]],
    runs: int,
) -> dict[str, dict]:
    """Run all cases in a persistent JVM, timing only in-memory renderFlame (1 warmup + measured)."""
    out: dict[str, dict] = {}
    user_home = work / "java-home"
    user_home.mkdir(parents=True, exist_ok=True)
    proc = subprocess.Popen(
        [
            java_bin,
            f"-Duser.home={user_home}",
            "-cp",
            runtime_cp,
            "BenchRenderProbe",
        ],
        cwd=ROOT,
        stdin=subprocess.PIPE,
        stdout=subprocess.PIPE,
        stderr=subprocess.DEVNULL,
        text=True,
    )
    assert proc.stdin is not None and proc.stdout is not None
    try:
        for name, rel_path, width, height, quality, solid in cases:
            if solid and sys.platform != "linux":
                continue
            flame = resolve_case_path(rel_path, work)
            job = "\t".join(
                [
                    str(flame),
                    str(width),
                    str(height),
                    str(quality),
                    PREVIEW_SEED,
                    "true" if solid else "false",
                ]
            )
            times_ms: list[float] = []
            expected_digest: str | None = None
            for step in range(runs + 1):
                proc.stdin.write(job + "\n")
                proc.stdin.flush()
                reply = proc.stdout.readline().strip()
                parts = reply.split("\t")
                if len(parts) != 3 or parts[0] != "OK":
                    raise RuntimeError(f"Java bench probe failed on {name}: {reply}")
                elapsed_ms = float(parts[1])
                digest = parts[2]
                if expected_digest is None:
                    expected_digest = digest
                elif expected_digest != digest:
                    raise RuntimeError(
                        f"Java non-deterministic hash on {name} run {step}: {expected_digest} != {digest}"
                    )
                if step > 0:
                    times_ms.append(elapsed_ms)
            times_ms.sort()
            out[name] = {
                "runs": runs,
                "fnv1a64": expected_digest,
                "min_ms": round(times_ms[0], 3),
                "median_ms": round(statistics.median(times_ms), 3),
            }
    finally:
        try:
            proc.stdin.close()
        except OSError:
            pass
        proc.wait(timeout=10)
    return out


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "--threads",
        type=int,
        nargs="+",
        default=None,
        help="Thread counts to benchmark (default: 1, 4, and min(cpu_count, 8)).",
    )
    parser.add_argument(
        "--runs", type=int, default=3, help="Measured runs per case (default: 3)."
    )
    parser.add_argument(
        "--skip-java", action="store_true", help="Skip JWildfire 9.20 comparison."
    )
    parser.add_argument("--json", action="store_true", help="Emit JSON summary to stdout.")
    args = parser.parse_args()

    cpu_count = os.cpu_count() or 1
    if args.threads is None:
        thread_counts = sorted({1, min(4, cpu_count), min(8, cpu_count)})
    else:
        thread_counts = sorted(set(args.threads))
        if 1 not in thread_counts:
            thread_counts = [1] + thread_counts

    build_env = os.environ.copy()
    subprocess.check_call(
        [
            "cargo",
            "build",
            "--release",
            "--locked",
            "-p",
            "rwildfire-cpu",
            "--example",
            "bench_cpu",
        ],
        cwd=ROOT,
        env=build_env,
        stdout=subprocess.DEVNULL,
    )
    target_dir = Path(build_env.get("CARGO_TARGET_DIR", ROOT / "target"))
    ext = ".exe" if os.name == "nt" else ""
    binary = target_dir / "release" / "examples" / f"bench_cpu{ext}"

    with tempfile.TemporaryDirectory(prefix="rwildfire-bench-") as tmp:
        work = Path(tmp)
        java_probe = None if args.skip_java else prepare_java_probe(work)
        java_results = (
            run_java_bench_warm(java_probe[0], java_probe[1], work, DEFAULT_CASES, args.runs)
            if java_probe is not None
            else {}
        )

        results = []
        for name, rel_path, width, height, quality, solid in DEFAULT_CASES:
            flame = resolve_case_path(rel_path, work)
            row: dict = {
                "case": name,
                "fixture": rel_path,
                "width": width,
                "height": height,
                "quality": quality,
                "solid": solid,
                "rust": {},
            }
            for t in thread_counts:
                row["rust"][str(t)] = run_rust_bench(
                    binary, flame, width, height, quality, t, solid, args.runs
                )
            if name in java_results:
                j = java_results[name]
                r1_hash = row["rust"]["1"]["fnv1a64"]
                if j["fnv1a64"] != r1_hash:
                    raise RuntimeError(
                        f"Rust 1T != Java 9.20 hash on {name}: rust={r1_hash} java={j['fnv1a64']}"
                    )
                row["java_9_20_1t_warm"] = j
            results.append(row)

    if args.json:
        print(json.dumps({"cpu_count": cpu_count, "results": results}, indent=2))
    else:
        print(f"CPU count: {cpu_count} | runs/case: {args.runs}")
        for row in results:
            t1 = row["rust"]["1"]["median_ms"]
            parts = [f"Rust-1T={t1:.1f}ms"]
            for t in thread_counts:
                if t == 1:
                    continue
                mt = row["rust"][str(t)]["median_ms"]
                speedup = t1 / mt if mt > 0 else 0.0
                parts.append(f"Rust-{t}T={mt:.1f}ms ({speedup:.2f}x)")
            if "java_9_20_1t_warm" in row:
                jm = row["java_9_20_1t_warm"]["median_ms"]
                vs_java = jm / t1 if t1 > 0 else 0.0
                parts.append(f"Java-1T(render)={jm:.1f}ms (Rust-1T {vs_java:.2f}x, parity=EXACT)")
            print(
                f"  {row['case']:20s} {row['width']}x{row['height']} q={row['quality']:3d}: "
                + " | ".join(parts)
            )
    return 0


if __name__ == "__main__":
    sys.exit(main())
