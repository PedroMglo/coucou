#!/usr/bin/env python3
"""Measure the compiled offline spike; never builds or accesses personal grants."""
import argparse
import hashlib
import json
import os
from pathlib import Path
import selectors
import subprocess
import time

ROOT = Path(__file__).resolve().parents[4]
SPIKE = ROOT / 'windows/spikes/cedar-policy'


def canonical_hash(path):
    text = path.read_text().replace('\r\n', '\n')
    return hashlib.sha256(text.encode()).hexdigest()


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--binary', required=True, type=Path)
    parser.add_argument('--output', required=True, type=Path)
    args = parser.parse_args()
    binary = args.binary.resolve(strict=True)
    result = subprocess.run([str(binary)], capture_output=True, text=True, check=True, timeout=30)
    data = json.loads(result.stdout)
    if data['differential']['cases'] != 1890 or data['differential']['mismatches']:
        raise SystemExit('differential failed or did not run the expected case set')
    data['sourceNormalization'] = 'LF'
    paths = [ROOT / 'windows/crates/pets-core/src/system_access.rs',
             ROOT / 'windows/crates/pets-core/src/system_access_tests.rs',
             ROOT / 'windows/src-tauri/src/pet_system_access.rs',
             SPIKE / 'Cargo.toml', SPIKE / 'Cargo.lock', Path(__file__).resolve(),
             *sorted((SPIKE / 'src').glob('*.rs'))]
    data['sourceFilesSha256'] = {str(p.relative_to(ROOT)): canonical_hash(p) for p in paths}
    child = subprocess.Popen([str(binary), '--idle-probe'], stdout=subprocess.PIPE, text=True)
    try:
        with selectors.DefaultSelector() as selector:
            selector.register(child.stdout, selectors.EVENT_READ)
            if not selector.select(5) or child.stdout.readline().strip() != 'READY':
                raise RuntimeError('idle probe did not become ready')
        def ticks():
            fields = Path(f'/proc/{child.pid}/stat').read_text().rsplit(')', 1)[1].split()
            return int(fields[11]) + int(fields[12])
        start = ticks()
        time.sleep(1)
        end = ticks()
        status = Path(f'/proc/{child.pid}/status').read_text().splitlines()
        data['idleProbe'] = {'elapsedSeconds': 1, 'cpuTicks': end - start,
                            'clockTicksPerSecond': os.sysconf('SC_CLK_TCK'),
                            'threads': int(next(line.split(':')[1] for line in status if line.startswith('Threads:'))),
                            'scope': 'one retained policy after an authorization call; not the desktop app'}
        if child.wait(timeout=5):
            raise RuntimeError('idle probe failed')
    finally:
        if child.poll() is None:
            child.kill()
            child.wait()
        child.stdout.close()
    data['binaryBytes'] = binary.stat().st_size
    data['binarySha256'] = hashlib.sha256(binary.read_bytes()).hexdigest()
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(data, indent=2) + '\n')


if __name__ == '__main__':
    main()
