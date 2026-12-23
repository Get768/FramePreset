import unittest
from tempfile import TemporaryDirectory
from pathlib import Path
from aethertune.state import sanitize, Preferences
from aethertune.power import PowerSession
A="381b4222-f694-41f0-9685-ff5bb260df2e"; B="8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c"; C="33333333-aaaa-bbbb-cccc-000000000000"
class StatePowerTest(unittest.TestCase):
 def test_setting_bounds(self):
    self.assertEqual(sanitize({"size":999,"mode":[],"portable_roots":17})["size"],28)
    with TemporaryDirectory() as d:
      p=Preferences(Path(d)); p.values["margin"]=13; p.save(); self.assertEqual(Preferences(Path(d)).values["margin"],13)
 def test_rollback_conflict(self):
    cur=[A]
    def run(*cmd):
      if cmd[0]=="/list": return f"GUID: {A} (Balanced) *\nGUID: {B} (High)"
      if cmd[0]=="/getactivescheme": return cur[0]
      cur[0]=cmd[1]; return ""
    with TemporaryDirectory() as d:
      p=PowerSession(Path(d),run); p.change(B); self.assertEqual(cur[0],B); cur[0]=C
      with self.assertRaises(RuntimeError): p.restore()
      self.assertEqual(cur[0],C); self.assertTrue(p.pending()); cur[0]=B; self.assertTrue(p.restore()); self.assertEqual(cur[0],A)
