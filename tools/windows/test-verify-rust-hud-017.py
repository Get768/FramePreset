import copy
import importlib.util
import tempfile
import unittest
from pathlib import Path

path = Path(__file__).with_name("verify-rust-hud-017.py")
spec = importlib.util.spec_from_file_location("hud", path)
v = importlib.util.module_from_spec(spec)
spec.loader.exec_module(v)


def fixture():
    r=dict(schema=1,protocol=v.PROTOCOL,status="complete",code="OK",package=copy.deepcopy(v.PIN),
           runner=dict(run_id=1234,image="20261213.340.1",os_build=26100,logical_cpus=4,kind="windows-2025-github-hosted"),
           guards={k:True for k in v.GUARDS},trials=[])
    for pair,hud in v.SCHEDULE:
        on=hud=="on"
        r["trials"].append(dict({k:True for k in v.REQUIRED},pair=pair,hud=hud,visible_hud_proof=on,
           start_gesture_count=int(on),state_checks=151,max_gap_ms=209,warmup_ms=8100,wall_ms=30200,
           cpu_100ns=(200 if on else 100)+pair,
           samples=[dict(ms=5000*i+50,bytes=(15_000 if on else 16_000)+i) for i in range(1,7)]))
    return r


class ProtocolTests(unittest.TestCase):
    def negative(self, record, code):
        with self.assertRaisesRegex(v.Invalid, "^"+code+"$"):
            v.verify(record)

    def test_signed_differences_and_units(self):
        out=v.verify(fixture()); m=out["metrics"]
        self.assertEqual([-1000]*3,m["private_commit_bytes"]["on_minus_off"]["by_pair"])
        self.assertAlmostEqual(100/(30200*100),m["cpu_percent_of_one_logical_core"]["on_minus_off"]["median"])
        self.assertFalse(out["compared_versions"]); self.assertFalse(out["tested_game_fps"])

    def test_bad_state(self):
        for k in v.REQUIRED:
            r=fixture(); r["trials"][5][k]=False; self.negative(r,"STATE_OR_EXIT")
        r=fixture(); r["trials"][1]["visible_hud_proof"]=False; self.negative(r,"GESTURE")
        r=fixture(); r["trials"][0]["start_gesture_count"]=1; self.negative(r,"GESTURE")
        r=fixture(); r["trials"][1]["start_gesture_count"]=2; self.negative(r,"GESTURE")

    def test_missing_and_reordered(self):
        r=fixture(); r["status"]="unavailable"; self.negative(r,"INCOMPLETE")
        r=fixture(); r["trials"].pop(); self.negative(r,"TRIAL_COUNT")
        r=fixture(); r["trials"].reverse(); self.negative(r,"ORDER")

    def test_exact_input_and_scope(self):
        r=fixture(); r["package"]["artifact_id"]=1; self.negative(r,"PACKAGE")
        r=fixture(); r["guards"]["no_global_input"]=False; self.negative(r,"GUARD_FAILED")
        r=fixture(); r["guards"]["known_preferences_absent"]=False; self.negative(r,"GUARD_FAILED")
        r=fixture(); r["protocol"]="framepreset-rust-017-minimized-system-hud"; self.negative(r,"PROTOCOL")
        r=fixture(); r["runner"]["kind"]="self-hosted"; self.negative(r,"RUNNER")

    def test_counters_and_sampling(self):
        r=fixture(); r["trials"][0]["cpu_100ns"]=-1; self.negative(r,"CPU")
        r=fixture(); r["trials"][1]["max_gap_ms"]=901; self.negative(r,"DURATION_OR_FOCUS")
        r=fixture(); r["trials"][1]["samples"].pop(); self.negative(r,"SAMPLE_COUNT")
        r=fixture(); r["trials"][5]["samples"][0]["bytes"]=None; self.negative(r,"SAMPLE")

    def test_safe_wire(self):
        with tempfile.TemporaryDirectory() as d:
            p=Path(d)/"receipt.json"
            for data,code in [(b'{"x":1,"x":2}',"DUPLICATE_FIELD"),(b'[NaN]',"NONFINITE"),(b' '*12001,"SIZE")]:
                p.write_bytes(data)
                with self.assertRaisesRegex(v.Invalid, code):
                    v.load(p)


if __name__=="__main__":
    unittest.main()
