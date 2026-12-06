import importlib.util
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

    def test_filters_refer_to_existing_original_tests(self):
        for test_filter in [*reference.CASES.values(), reference.CRASH]:
            parts = test_filter.rstrip(':').split('::')
            if parts[-1] == 'tests' and parts[0] == 'local_chat':
                path = reference.ROOT / 'windows/src-tauri/src/local_chat.rs'
                self.assertIn('mod tests', path.read_text())
            elif 'runtime_ollama' in parts:
                path = reference.ROOT / 'windows/src-tauri/src/local_chat_runtime_ollama.rs'
                self.assertIn('mod tests', path.read_text())
            else:
                path = reference.ROOT / 'windows/src-tauri/src/pet_runtime' / (parts[1] + '.rs')
                text = path.read_text()
                if len(parts) == 3:
                    self.assertIn('fn ' + parts[2] + '(', text)


if __name__ == '__main__':
    unittest.main()
