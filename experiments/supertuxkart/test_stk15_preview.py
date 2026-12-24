import unittest
from stk15_preview import preview

BASE = (b'<?xml version="1.0"?>\r\n<stkconfig version="8" >\r\n'
        b'<!-- scale_rtts_factor="1.000" -->\n'
        b'<Video\n width="1280" enable_dynamic_lights="true"\n scale_rtts_factor="1.000" >\n'
        b'</Video>\n<Player name="Jos\xc3\xa9" />\n</stkconfig>\r\n')
START = b'\n scale_rtts_factor="1.000" >'

class PreviewTest(unittest.TestCase):
    def test_exact_bytes(self):
        for prefix in (b'', b'\xef\xbb\xbf'):
            for preset, text in (('balanced', b'0.85'), ('performance', b'0.70')):
                before = prefix + BASE
                old, after = preview(before, preset)
                self.assertEqual(old, '1.000')
                self.assertEqual(after, before.replace(START, b'\n scale_rtts_factor="' + text + b'" >'))

    def test_never_increase(self):
        for old in (b'0.850000', b'0.50'):
            b = BASE.replace(START, START.replace(b'1.000', old))
            self.assertIs(preview(b, 'balanced')[1], b)

    def test_fail_closed(self):
        bad = [
            BASE.replace(b'version="8"', b'version="7"'),
            BASE.replace(b'enable_dynamic_lights="true"', b'enable_dynamic_lights="false"'),
            BASE.replace(START,b'>'),
            BASE.replace(b'</Video>', b'</Video><Video />'),
            BASE.replace(START,b' scale_rtts_factor="0.5"'+START),
            BASE.replace(START, START.replace(b'1.000',b'&#49;')),
            BASE.replace(START,START.replace(b'1.000',b'0.00')),
            BASE.replace(START,START.replace(b'1.000',b'1e0')),
            BASE.replace(b'<stkconfig',b'<!DOCTYPE stkconfig SYSTEM "file:///tmp/no"><stkconfig'),
            BASE.replace(b'<stkconfig',b'<?example data?><stkconfig'),
            BASE.replace(b'version="1.0"',b'version="1.0" encoding="ISO-8859-1"'),
            BASE[:-18],
            BASE + b' ' * (256*1024),
        ]
        for data in bad:
            with self.subTest(data=data[:120]), self.assertRaises(ValueError):
                preview(data, 'balanced')

if __name__ == "__main__":
    unittest.main()
