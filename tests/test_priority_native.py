"""Opt-in Windows handle acceptance on one private child, never a game or the host."""
from pathlib import Path
import os
import subprocess
import sys
import unittest

from aethertune.process_priority import _Windows, NORMAL, ABOVE_NORMAL


@unittest.skipUnless(os.name=="nt" and os.environ.get("FRAMEPRESET_NATIVE_PRIORITY_TEST")=="1",
                     "opt-in Windows test for an owned synthetic child")
class NativePriorityHandleTests(unittest.TestCase):
    def test_raise_and_restore_only_an_owned_disposable_child(self):
        api=_Windows()
        caller=api.caller()
        if caller.elevated or caller.app_container or caller.session<=0:
            self.skipTest("an ordinary interactive Windows user is required")

        exe=Path(sys.executable).absolute()
        if not exe.is_file():
            self.skipTest("an installed Python executable is required")
        child=subprocess.Popen(
            [str(exe),"-I","-S","-B","-c","import time; time.sleep(8)"],
            stdin=subprocess.DEVNULL,stdout=subprocess.DEVNULL,stderr=subprocess.DEVNULL,
            creationflags=subprocess.CREATE_NO_WINDOW | subprocess.NORMAL_PRIORITY_CLASS,
        )
        try:
            with api.open(child.pid,write=True) as owned:
                ident=api.identity(owned)
                self.assertEqual(ident.pid,child.pid)
                self.assertGreater(ident.created,0)
                self.assertEqual(ident.owner,caller)
                self.assertFalse(ident.critical or ident.protected)
                self.assertTrue(exe.samefile(ident.exe))
                self.assertEqual(api.get(owned),NORMAL)
                try:
                    api.change(owned,ABOVE_NORMAL)
                    self.assertEqual(api.get(owned),ABOVE_NORMAL)
                finally:
                    if api.identity(owned)==ident and api.get(owned)==ABOVE_NORMAL:
                        api.change(owned,NORMAL)
                self.assertEqual(api.get(owned),NORMAL)
        finally:
            # Join exactly the process we created; it sleeps and cannot leave data behind.
            if child.poll() is None:
                child.terminate()
            child.wait(timeout=5)
