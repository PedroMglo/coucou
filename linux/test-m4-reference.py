#!/usr/bin/env python3
"""Run existing F1/F2 tests through the native build lease; never accepts a release."""
import argparse
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
# Real test paths: several files are mounted with #[path] under nested modules,
# so the filter follows the module tree, not the file name.
PROCESS = ('pet_runtime::lease_controller::message_controller::tests::delegation_tests::funding_tests::'
           'funded_inference_tests::peer_iteration_driver_tests::peer_publication_recovery_tests::process_tests::')
MEMORY = PROCESS + 'selected_memory_process_recovery_tests::'
CASES = {
    'local-chat': 'local_chat::tests::',
    'ollama-native': 'local_chat::runtime_ollama::tests::',
    'funded-recovery': MEMORY + 'funded_planning_recovery::funded_planning_real_process_handoff_preserves_original_escrow_and_late_revocation',
    'peer-recovery': PROCESS,
    'memory-recovery': MEMORY,
    'stop-closure': 'pet_runtime::lease_controller::dispatcher::closure::tests::',
}
# Nested cases run once, in their own phase.
SKIPS = {
    'peer-recovery': ['selected_memory_process_recovery_tests::'],
    'memory-recovery': ['funded_planning_recovery::'],
}
CRASH = 'pet_runtime::system_effect_crash_tests::native_system_effect_crash_preserves_unknown_budget_and_refuses_replay_before_and_after_real_effect'


def test_summary(log, returncode):
    rows = re.findall(r'test result: (ok|FAILED)\. (\d+) passed; (\d+) failed;', log)
    passed = sum(int(row[1]) for row in rows)
    failed = sum(int(row[2]) for row in rows)
    return {'passed': passed, 'failed': failed, 'ok': returncode == 0 and bool(rows)
            and passed > 0 and failed == 0 and all(row[0] == 'ok' for row in rows)}


def main(argv=None):
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--list', action='store_true')
    parser.add_argument('--mode', choices=['fixtures', 'native-crash'], default='fixtures')
    parser.add_argument('--sdk-id')
    parser.add_argument('--target', default=os.environ.get('CARGO_TARGET_DIR'))
    parser.add_argument('--compatibility-lock')
    parser.add_argument('--cargo', default=str(Path.home() / '.cargo/bin/cargo'))
    args = parser.parse_args(argv)
    cases = CASES if args.mode == 'fixtures' else {'native-effect-crash': CRASH}
    if args.list:
        print(json.dumps(cases, indent=2))
        return 0
    if not args.sdk_id or not args.target or not args.compatibility_lock:
        parser.error('load the pinned project environment and supply --sdk-id, --target and --compatibility-lock')
    runner = shutil.which('storage-governance')
    if not runner or not Path(args.cargo).is_file() or not Path(args.target).is_dir():
        parser.error('native storage-governance, Cargo and the trusted target must already exist')
    build = ROOT / '.build'
    if build.is_symlink():
        parser.error('project build directory must not be a symlink')
    build.mkdir(exist_ok=True)
    export = Path(tempfile.mkdtemp(prefix='m4-reference-', dir=build))
    rows = []
    for name, test_filter in cases.items():
        command = [runner, 'build-run', '--project', str(ROOT / 'windows'),
                   '--sdk-id', args.sdk_id, '--existing-target', args.target,
                   '--compatibility-lock', args.compatibility_lock, '--',
                   args.cargo, 'test', '--offline', '--locked', '-p', 'coucou',
                   '--lib', test_filter, '--']
        env = dict(os.environ, RUST_MIN_STACK='4194304')
        if args.mode == 'native-crash':
            private = export / 'native-effect'
            private.mkdir(mode=0o700)
            env['COUCOU_SYSTEM_EFFECT_CRASH_EXPORT'] = str(private)
            command += ['--exact', '--ignored']
        for skip in SKIPS.get(name, []):
            command += ['--skip', skip]
        command += ['--nocapture', '--test-threads=1']
        logfile = export / (name + '.log')
        with logfile.open('w') as stream:
            result = subprocess.run(command, cwd=ROOT, env=env, stdout=stream, stderr=subprocess.STDOUT, check=False)
        summary = test_summary(logfile.read_text(errors='replace'), result.returncode)
        rows.append({'case': name, 'filter': test_filter, 'returncode': result.returncode, **summary})
        print(f"{name}: {'PASS' if summary['ok'] else 'FAIL'} ({summary['passed']} passed)", flush=True)
        # A misspelled filter or failed phase must not produce a green receipt.
        if not summary['ok']:
            break
    receipt = {'schema': 1, 'sourceRevision': subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
               'dirty': bool(subprocess.check_output(['git', 'status', '--porcelain'], cwd=ROOT, text=True)),
               'mode': args.mode, 'cases': rows,
               'ok': len(rows) == len(cases) and all(row['ok'] for row in rows),
               'scope': 'original native library fixtures; no installed desktop or reboot acceptance',
               'installedAcceptance': False, 'issuesClosed': False}
    (export / 'RESULT.json').write_text(json.dumps(receipt, indent=2) + '\n')
    print(export / 'RESULT.json')
    return 0 if receipt['ok'] else 1


if __name__ == '__main__':
    raise SystemExit(main())
