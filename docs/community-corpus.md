# Community flame corpus audit

The [#75 milestone](https://github.com/olympum/rwildfire/issues/75) targets 300 distinct unmodified exact files, including 25 from each collection. This opt-in audit uses about 1 GB of input archives; it does not run in regular CI or vendor flame assets.

On Linux, with Cargo and JDK 8 available, run from the repository root:

```sh
mkdir -p artifacts/corpus-v1
curl -fL https://codeload.github.com/snicker02/Myflames/tar.gz/e2301b13ba3b4c12c73bd25dead917917aa4475a -o artifacts/corpus-v1/myflames.tar.gz
curl -fL https://codeload.github.com/chronologicaldot/FRACTALLOOT/tar.gz/c5917bae950980dcaa31bdf0c693b0333714b6de -o artifacts/corpus-v1/fractalloot.tar.gz
python3 tools/oracle.py prepare
python3 tools/check_corpus.py artifacts/corpus-v1
```

The runner verifies both checksums and reads archive members without extracting their paths. It adds two non-TINA files from the pinned JWildfire source. Each file is tested as one document; packs aren't split. The authors are Brad Stefanov (Myflames) and Nic Anderson (Fractal Loot).

The pinned Java reader and renderer resolve OPTIX and OIDN to `NONE` on
Linux. The audit verifies the effective Java mode without overriding it. Rust
uses the same fallback only for this Linux audit, including companion fields
on documents with no selector. Ordinary preview loads still reject active
denoiser requests. The Linux audit also reproduces Java’s procedural fallback
for a missing Windows gradient-map filename on a single diffuse layer.
Present maps and other resource layouts are not supported.

The runner compares 160×120 production stills at quality 20, using a seeded single worker, projection jitter explicitly overridden to 0.25/0.5 on both renderers (without changing the document bytes), and legacy density estimation disabled. It compares two fresh Java captures before counting a nonempty exact raster and decoded RGB/RGBA match. It reports external assets separately rather than loading them. Two exact TINA controls are mandatory and excluded from the count. The artifact directory holds per-file JSONL and a summary with provenance. Use `--source` for a clean pinned Java checkout and `--require-goal` to enforce the milestone on a clean Rust checkout.
