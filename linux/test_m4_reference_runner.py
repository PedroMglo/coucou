import importlib.util
import re
from pathlib import Path
import unittest

spec = importlib.util.spec_from_file_location('reference', Path(__file__).with_name('test-m4-reference.py'))
reference = importlib.util.module_from_spec(spec)
spec.loader.exec_module(reference)


class ReferenceReceiptTests(unittest.TestCase):
    def test_empty_filter_compile_only_or_failing_process_cannot_pass(self):
        for log, code in [('', 0), ('Finished test profile', 0),
                          ('test result: ok. 0 passed; 0 failed;', 0),
                          ('test result: ok. 3 passed; 0 failed;', 1),
                          ('test result: FAILED. 3 passed; 1 failed;', 0)]:
            self.assertFalse(reference.test_summary(log, code)['ok'])

    def test_doc_tests_cannot_hide_a_failed_native_phase(self):
        log = 'test result: FAILED. 2 passed; 1 failed;\ntest result: ok. 0 passed; 0 failed;'
        self.assertFalse(reference.test_summary(log, 0)['ok'])
        self.assertEqual(reference.test_summary('test result: ok. 3 passed; 0 failed;', 0),
                         {'passed': 3, 'failed': 0, 'ok': True})

    def test_filters_follow_declared_module_paths(self):
        # A file name is not a module path: each segment must be a declared module.
        source = '\n'.join(path.read_text() for path in (reference.ROOT / 'windows/src-tauri/src').rglob('*.rs'))
        for test_filter in [*reference.CASES.values(), reference.CRASH,
                            *(skip for skips in reference.SKIPS.values() for skip in skips)]:
            parts = [part for part in test_filter.split('::') if part]
            last = parts[-1] if not test_filter.endswith('::') else None
            for module in parts[:-1] if last else parts:
                declared = re.search(r'\bmod ' + module + r'\s*[;{]', source)
                self.assertTrue(declared, f'{test_filter}: no `mod {module}`')
            if last:
                self.assertTrue('fn ' + last + '(' in source, f'{test_filter}: no `fn {last}`')
        self.assertTrue(set(reference.SKIPS) <= set(reference.CASES))

if __name__ == '__main__':
    unittest.main()
