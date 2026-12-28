"""Read-only admission check for a separately prepared Windows test account.

This prevents several unsuitable environments from starting qualification.
It does not prove account provisioning, setup, uninstall or game behavior.
"""
import csv
import ctypes
import io
import os
from pathlib import Path
import re
import subprocess
import sys

SID = re.compile(r"S-1-(?:[0-9]+-)*[0-9]+\Z", re.ASCII)
ADMINISTRATORS = "S-1-5-32-544"
INTERACTIVE = "S-1-5-4"
MEDIUM = "S-1-16-8192"


def token_rows(output, width, sid_index):
    rows = list(csv.reader(io.StringIO(output), strict=True))
    if not rows or any(len(row) != width or
                        not SID.fullmatch(row[sid_index]) for row in rows):
        raise ValueError("unrecognized whoami CSV")
    return [row[sid_index] for row in rows]


def check_token(user_csv, group_csv):
    users = token_rows(user_csv, 2, 1)
    if len(users) != 1 or not users[0].startswith("S-1-5-21-"):
        raise ValueError("expected one ordinary Windows user SID")
    groups = token_rows(group_csv, 4, 2)
    if ADMINISTRATORS in groups:
        raise ValueError("Administrators group present, including deny-only")
    if INTERACTIVE not in groups:
        raise ValueError("no interactive logon group")
    if [sid for sid in groups if sid.startswith("S-1-16-")] != [MEDIUM]:
        raise ValueError("expected exactly one medium integrity label")
    return users[0]


def check_current_environment():
    import winreg

    # Resolve the system tool from Windows, not the current directory or PATH.
    directory = ctypes.create_unicode_buffer(32768)
    length = ctypes.windll.kernel32.GetSystemDirectoryW(directory, len(directory))
    if not 0 < length < len(directory):
        raise ValueError("Windows system directory unavailable")
    whoami = Path(directory.value) / "whoami.exe"

    def query(kind):
        result = subprocess.run([str(whoami), kind, "/fo", "csv", "/nh"],
                                capture_output=True, check=True, timeout=5)
        if len(result.stdout) > 65536 or result.stderr:
            raise ValueError("unexpected whoami response")
        # SIDs and CSV delimiters are ASCII; names/attributes are not inspected.
        return result.stdout.decode("oem", errors="replace")

    sid = check_token(query("/user"), query("/groups"))
    with winreg.OpenKey(winreg.HKEY_USERS, sid, access=winreg.KEY_READ):
        pass
    local = ctypes.create_unicode_buffer(260)
    # CSIDL_LOCAL_APPDATA, with no create flag.
    rc = ctypes.windll.shell32.SHGetFolderPathW(None, 0x001C, None, 0, local)
    if rc != 0 or not local.value or not Path(local.value).is_dir():
        raise ValueError("current Local AppData directory unavailable")


def main():
    if os.name != "nt":
        print("Standard-account preflight requires Windows.", file=sys.stderr)
        return 2
    try:
        check_current_environment()
    except ValueError as exc:
        print(f"Standard-account preflight refused: {exc}.", file=sys.stderr)
        return 3
    except (OSError, subprocess.SubprocessError, csv.Error):
        print("Standard-account preflight could not read token or profile.",
              file=sys.stderr)
        return 3
    print("FRAMEPRESET_STANDARD_ACCOUNT_PREFLIGHT_PASS "
          "interactive=yes medium=yes admins_group=absent profile=loaded setup=not_run")
    return 0


if __name__ == "__main__":
    sys.exit(main())
