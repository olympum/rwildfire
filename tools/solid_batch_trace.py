"""Compile an isolated copy of the pinned Java raster with read-only batch hooks."""

import os
import subprocess

import oracle


RASTER = "org/jwildfire/create/tina/base/raster/RasterFloatIntForSolidRendering.java"


def compile_trace_raster(export, jdk, work, runtime_cp):
    source = (export / "src" / RASTER).read_bytes()
    for anchor, hook in (
        (b"super.allocRaster(flame, pWidth, pHeight, pOversample, pSampleDensity);",
         b"SolidBatchTrace.start(flame, pWidth, pHeight);"),
        (b"public synchronized void addSamples(PlotSample[] pPlotBuffer, int pCount) {",
         b"SolidBatchTrace.batch(-1, pPlotBuffer, pCount);"),
        (b"public void addShadowMapSamples(int pShadowMapIdx, PlotSample[] pPlotBuffer, int pCount) {",
         b"SolidBatchTrace.batch(pShadowMapIdx, pPlotBuffer, pCount);"),
        (b"public void finalizeRaster() {", b"SolidBatchTrace.finish();"),
    ):
        if source.count(anchor) != 1:
            raise oracle.OracleError(f"solid batch instrumentation anchor changed: {anchor!r}")
        source = source.replace(anchor, anchor + b"\n    " + hook)
    derived = work / "trace-src" / RASTER
    derived.parent.mkdir(parents=True)
    derived.write_bytes(source)
    classes = work / "trace-classes"
    classes.mkdir()
    recorder = oracle.ROOT / "oracle/SolidBatchTrace.java"
    subprocess.run([jdk["javac"], "-encoding", "ISO-8859-1", "-proc:none", "-cp", runtime_cp,
                    "-d", str(classes), str(derived), str(recorder)], check=True, timeout=120)
    return os.pathsep.join((str(classes), runtime_cp)), {
        "recorder_sha256": oracle.sha256_file(recorder),
        "derived_source_sha256": oracle.sha256_file(derived),
    }
