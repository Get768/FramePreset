"""Entry-point and regression checks. Synthetic data only."""
import os,subprocess,sys,tempfile,unittest,json
from pathlib import Path
from unittest.mock import patch
from aethertune.power import PowerSession
from aethertune.state import sanitize
A="381b4222-f694-41f0-9685-ff5bb260df2e";B="8c5e7fda-e8bf-4a96-9a85-a6e23a8c635c";C="33333333-aaaa-bbbb-cccc-000000000000"
class ReleaseTest(unittest.TestCase):
 def test_cross_instance(self):
    with tempfile.TemporaryDirectory() as td:
      state=[A]; self_ref=[]
      def fake(*c):
        if c[0]=="/list":
          if self_ref:
            b=self_ref.pop()
            with self.assertRaises(RuntimeError): b.change(B)
          return "\n".join(f"{guid} (Plan)" for guid in (A,B,C))
        if c[0]=="/getactivescheme":return state[0]
        state[0]=c[1];return ""
      a=PowerSession(Path(td),fake);b=PowerSession(Path(td),fake); self_ref.append(b)
      a.change(C); self.assertFalse(b.restore(only_owned=True));self.assertEqual(state[0],C)
      self.assertTrue(b.restore());b.change(B);self.assertFalse(a.restore(only_owned=True));self.assertEqual(state[0],B);self.assertTrue(b.restore(only_owned=True));self.assertEqual(state[0],A)
 def test_argv_reject(self):
    root=Path(__file__).resolve().parents[1]
    result=subprocess.run([sys.executable,"-B","-m","aethertune","--pid","5"],cwd=root,capture_output=True)
    self.assertEqual(result.returncode,2)
 def test_csv_cli(self):
    root=Path(__file__).resolve().parents[1]
    result=subprocess.run([sys.executable,"-B","-m","aethertune","--analyze-csv","examples/synthetic-frames.csv"],cwd=root,capture_output=True)
    self.assertEqual(result.returncode,0,result.stderr)
    obj=json.loads(result.stdout);self.assertGreaterEqual(obj["samples"],1000);self.assertEqual(obj["status"],"offline");self.assertIsNotNone(obj["low_01"])
