"""Opt-in exact-render audit for the pinned community corpus in #75."""
import argparse
from collections import Counter, defaultdict
from concurrent.futures import ThreadPoolExecutor
from hashlib import sha256
import json
import os
from pathlib import Path
import re
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile

import oracle

ARCHIVES = {
    'myflames': (1012, 'b0cf22883ed80365ea712ff6f5d42b6c021ce65d7d01bdbf29c1020da8a7dd4e'),
    'fractalloot': (1985, '7e7dc50c70a51a447fdafe8785db7165ad0586393a6382d95deda21b65f8460f'),
}
ARGS = ['160', '120', '20', '741103597', '0.25', '0.5', '--corpus']


def sources(directory, export):
    for name, (expected, digest) in ARCHIVES.items():
        path = directory / (name + '.tar.gz')
        if oracle.sha256_file(path) != digest:
            raise oracle.OracleError(f'archive checksum mismatch: {path}')
        with tarfile.open(path, 'r:gz') as archive:
            members = [m for m in archive if m.isfile() and m.name.lower().endswith(('.flame', '.flam3'))]
            if len(members) != expected or len({m.name for m in members}) != expected:
                raise oracle.OracleError(f'unexpected archive inventory: {path}')
            for member in members:
                with archive.extractfile(member) as stream:
                    yield name, member.name.split('/', 1)[1], stream.read()
    for rel in ('resources/flames/benchmark1.flame', 'FARenderJWF/selftest.flame'):
        yield 'upstream', rel, (export / rel).read_bytes()
    for name in ('TINA0010', 'TINA0012'):
        yield 'control', name, (export / 'resources/flames' / (name + '.flame')).read_bytes()


def capture(prefix, solid=False):
    files = list(prefix.parent.glob(prefix.name + '.rgb*'))
    if len(files) != 1 or files[0].suffix not in ('.rgb', '.rgba'):
        raise oracle.OracleError(f'missing or ambiguous pixels: {prefix}')
    stride = 3 if files[0].suffix == '.rgb' else 4
    pixels = files[0].read_bytes()
    if solid:
        raster = prefix.with_suffix('.solid').read_bytes()
        w, h, lights = struct.unpack_from('>III', raster) if len(raster) >= 12 else (0, 0, 0)
        size = 85 + 8 * lights
        if (stride != 3 or len(pixels) != 160 * 120 * 3 or w < 160 or h < 120
                or lights != 2 or len(raster) != 12 + w * h * size):
            raise oracle.OracleError(f'invalid solid capture dimensions: {prefix}')
        occupied = sum(raster[12::size])
        if any(flag > 1 for flag in raster[12::size]):
            raise oracle.OracleError(f'invalid solid occupancy flags: {prefix}')
        return raster, pixels, occupied
    raster = prefix.with_suffix('.raster').read_bytes()
    w, h = struct.unpack_from('>II', raster) if len(raster) >= 8 else (0, 0)
    if len(pixels) != 160 * 120 * stride or w < 160 or h < 120 or len(raster) != 8 + w * h * 16:
        raise oracle.OracleError(f'invalid capture dimensions: {prefix}')
    hits = sum(count for (count,) in struct.iter_unpack('>I12x', raster[8:]))
    return raster, pixels, hits


def classify(reference, repeat, candidate):
    if reference != repeat:
        return 'unmeasured', 'Java did not repeat exactly'
    if reference[:2] != candidate[:2]:
        parts = [name for name, a, b in zip(('raster', 'pixels'), reference, candidate) if a != b]
        return 'different', ' and '.join(parts)
    if not reference[2]:
        return 'exact_empty', 'zero raster hits (excluded from exact totals)'
    return 'exact', ''


def audit(item, work, rust, java, cp, control_captures):
    corpus, name, data = item
    row = {'corpus': corpus, 'path': name, 'sha256': sha256(data).hexdigest()}

    def finish(status, detail=''):
        return dict(row, status=status, detail=detail)

    with tempfile.TemporaryDirectory(dir=work) as tmp:
        tmp = Path(tmp)
        flame = tmp / 'input.flame'
        flame.write_bytes(data)
        target = tmp / 'rust'
        try:
            run = subprocess.run([rust, flame, target, *ARGS], cwd=tmp, capture_output=True, timeout=60)
        except subprocess.TimeoutExpired:
            return finish('rust_error', 'timeout')
        detail = run.stderr.decode(errors='replace').strip()[-2000:]
        if run.returncode == 21:
            return finish('rejected', detail)
        if run.returncode == 22:
            return finish('unmeasured', detail)
        if run.returncode:
            return finish('rust_error', detail)
        if re.search(rb'\b(?:background_image|[\w]+_ressource\w*)\s*=', data, re.I):
            return finish('unmeasured', 'asset-bearing input excluded from Java execution')
        solid = target.with_suffix('.solid').is_file()
        java_args = [*ARGS[:-1], '--solid'] if solid else ARGS
        if solid:
            row['raster_format'] = 'solid'
        references = []
        for i in range(2):
            home, output = tmp / f'home{i}', tmp / f'java{i}'
            home.mkdir()
            try:
                run = subprocess.run([java, '-Xmx256m', '-Djava.awt.headless=true', f'-Duser.home={home}',
                                      '-cp', cp, 'WholeRenderProbe', flame, output, *java_args],
                                     cwd=tmp, capture_output=True, timeout=60)
            except subprocess.TimeoutExpired:
                return finish('java_error', 'timeout')
            if run.returncode:
                return finish('java_error', run.stderr.decode(errors='replace').strip()[-2000:])
            references.append(capture(output, solid))
        candidate = capture(target, solid)
        if corpus == "control":
            control_captures[name] = (*references, candidate)
        for label, (raster, pixels, hits) in zip(('java', 'java_repeat', 'rust'), [*references, candidate]):
            row[label] = {'raster_sha256': sha256(raster).hexdigest(),
                          'pixels_sha256': sha256(pixels).hexdigest(), 'hits': hits}
        return finish(*classify(*references, candidate))


def check(args):
    if sys.platform != "linux":
        raise oracle.OracleError("the pinned corpus audit requires Linux")
    root = oracle.ROOT
    info = oracle.resolve_source(args.source)
    export = oracle.CACHE / info['export']
    jdk = oracle.resolve_toolchain()
    artifacts = root / 'artifacts'
    artifacts.mkdir(exist_ok=True)
    work = Path(tempfile.mkdtemp(prefix='corpus-audit.', dir=artifacts))
    print(f'check-corpus: artifacts={work}', flush=True)
    def git(*command):
        return subprocess.check_output(['git', *command], cwd=root, env=oracle.git_environment())

    head = git('rev-parse', 'HEAD').decode().strip()
    dirty = bool(git('status', '--porcelain', '--untracked-files=all')) or any(
        not row.startswith(b'H ') for row in git('ls-files', '-v', '-z').split(b'\0') if row
    )
    if args.require_goal and dirty:
        raise oracle.OracleError('goal requires a clean tree')
    build_root = root
    if not dirty:
        # Build from the recorded immutable commit, not a shared working tree or target.
        build_root = work / 'source'
        build_root.mkdir()
        snapshot = work / 'source.tar'
        with snapshot.open('wb') as out:
            subprocess.run(['git', 'archive', head], cwd=root, env=oracle.git_environment(),
                           stdout=out, check=True, timeout=120)
        with tarfile.open(snapshot) as archive:
            archive.extractall(build_root, filter='data')
        snapshot.unlink()
    classes = work / 'classes'
    classes.mkdir()
    probe = work / 'WholeRenderProbe.java'
    shutil.copyfile(build_root / 'oracle/WholeRenderProbe.java', probe)
    probe_digest = oracle.sha256_file(probe)
    jars = oracle.classpath(export)
    subprocess.run([jdk['javac'], '-encoding', 'ISO-8859-1', '-proc:none', '-cp', jars,
                    '-sourcepath', str(export / 'src'), '-d', str(classes), str(probe)], check=True, timeout=600)
    cp = os.pathsep.join((str(classes), str(export / 'src'), str(export / 'resources'), jars))
    build = subprocess.run(['cargo', 'build', '--quiet', '--locked', '--release', '-p', 'rwildfire-cpu',
                            '--example', 'capture_whole_render', '--message-format=json'],
                           cwd=build_root, capture_output=True, text=True, check=True, timeout=600)
    outputs = [record['executable'] for line in build.stdout.splitlines() if (record := json.loads(line)).get('executable')]
    if len(outputs) != 1:
        raise oracle.OracleError('expected one Rust capture executable')
    rust = work / "capture_whole_render"
    shutil.copy2(outputs[0], rust)
    binary_digest = oracle.sha256_file(rust)
    counts, exact = defaultdict(Counter), defaultdict(set)
    blockers, controls, unmeasured = Counter(), [], Counter()
    control_captures = {}
    with (work / 'results.jsonl').open('w', encoding='utf-8') as out, ThreadPoolExecutor(max_workers=args.jobs) as pool:
        for row in pool.map(lambda item: audit(item, work, rust, jdk['java'], cp, control_captures), sources(args.archives, export)):
            out.write(json.dumps(row, sort_keys=True) + '\n')
            corpus, status = row['corpus'], row['status']
            counts[corpus][status] += 1
            if corpus == 'control':
                controls.append(row)
            elif status == 'exact':
                exact[corpus].add(row['sha256'])
            elif status == 'rejected':
                blockers[re.sub(r' at \d+:\d+$', '', row['detail'])] += 1
            elif status == 'unmeasured':
                unmeasured[row['detail']] += 1
    if len(controls) != 2 or any(r['status'] != 'exact' for r in controls):
        raise oracle.OracleError('expected two exact, nonempty TINA controls')
    reference, repeat, _ = control_captures['TINA0010']
    _, _, wrong = control_captures['TINA0012']
    if classify(reference, repeat, wrong) != ('different', 'raster and pixels'):
        raise oracle.OracleError('crossed TINA controls must differ in both raster and pixels')
    distinct = len(set().union(*exact.values()))
    report = {'counts': dict(counts), 'distinct_exact': distinct,
              'distinct_exact_by_corpus': {name: len(exact[name]) for name in (*ARCHIVES, 'upstream')},
              'top_first_rejections': blockers.most_common(20), 'archives': ARCHIVES, 'render_args': ARGS,
              'upstream_commit': info['upstream_commit'], 'upstream_tree': info['source_tree'],
              'upstream_digest': info['source_digest_sha256'], 'java_version': jdk['java_version'],
              'javac_version': jdk['javac_version'], 'unmeasured_reasons': dict(unmeasured),
              'rust_head': head, 'rust_tree_dirty': dirty,
              'java_probe_sha256': probe_digest, 'rust_binary_sha256': binary_digest}
    (work / 'summary.json').write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    print(json.dumps(report, indent=2))
    if args.require_goal and (report['rust_tree_dirty'] or distinct < 300 or any(len(exact[name]) < 25 for name in ARCHIVES)):
        raise oracle.OracleError('goal requires a clean tree, 300 distinct exact overall and 25 distinct exact per collection')


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archives', type=Path, help='directory with the two pinned corpus tarballs')
    parser.add_argument('--source', type=Path, help='clean pinned JWildfire checkout')
    parser.add_argument('--jobs', type=int, choices=range(1, 5), default=4)
    parser.add_argument('--require-goal', action='store_true', help='fail unless the #75 target is reached')
    args = parser.parse_args()
    try:
        check(args)
    except (oracle.OracleError, OSError, tarfile.TarError, subprocess.SubprocessError) as err:
        parser.exit(1, f'check-corpus: {err}\n')


if __name__ == '__main__':
    main()
