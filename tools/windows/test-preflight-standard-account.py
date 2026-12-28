"""Portable fixture tests; these do not inspect a real Windows token."""
from pathlib import Path
import csv
import runpy
import unittest

check = runpy.run_path(str(Path(__file__).with_name(
    "preflight-standard-account.py")))["check_token"]
USER = '"Compte, essai","S-1-5-21-10-20-30-1001"\r\n'
GROUPS = ('"Connexion interactive","Type local","S-1-5-4","Activé"\r\n'
          '"Intégrité moyenne","Étiquette","S-1-16-8192",""\r\n')


class TokenFixtures(unittest.TestCase):
    def test_localized_names_with_quoted_comma(self):
        self.assertEqual(check(USER, GROUPS), "S-1-5-21-10-20-30-1001")

    def test_admin_sid_refused_even_when_deny_only(self):
        with self.assertRaisesRegex(ValueError, "Administrators"):
            check(USER, GROUPS + '"Admin","Group","S-1-5-32-544","Deny only"\n')

    def test_high_or_unknown_integrity_refused(self):
        for bad in [GROUPS.replace("8192", "12288"), GROUPS.replace("S-1-16-8192", "S-1-1-0"),
                    GROUPS + '"Other","Type","S-1-16-8192",""\n']:
            with self.assertRaisesRegex(ValueError, "integrity"):
                check(USER, bad)

    def test_no_interactive_group_refused(self):
        with self.assertRaisesRegex(ValueError, "interactive"):
            check(USER, GROUPS.replace("S-1-5-4", "S-1-5-3"))

    def test_bad_rows_and_service_sid_refused(self):
        for bad_user, bad_groups in [(USER.replace("S-1-5-21-10-20-30-1001", "S-1-5-18"), GROUPS),
                                     (USER + USER, GROUPS), (USER, GROUPS + "not CSV"),
                                     (USER, '"unfinished'), (USER, "")]:
            with self.assertRaises((ValueError, csv.Error)):
                check(bad_user, bad_groups)


if __name__ == "__main__":
    unittest.main()
