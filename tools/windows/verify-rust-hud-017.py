"""Parse the Rust-only native HUD receipt. Does not launch Windows or the app."""
import argparse
import json
import re
import statistics
from pathlib import Path

PROTOCOL = "framepreset-rust-017-background-system-hud"
PIN = {
    "commit": "7cfc34e0c2f389cffbcd8a25c6bd3037140cdae2",
    "artifact_run": 51532324171,
    "artifact_id": 17744858894,
    "portable_sha256": "b74dfca7ea5b87f4a8fc271bd62ec5496b8567a9efbab6bbfacb56e1ee8d3c9e",
    "exe_sha256": "806583955c4b0714d1f30f417ef84bb89f8570f643ac983c6ce484a618bf44d2",
}
SCHEDULE = [(1, "off"), (1, "on"), (2, "on"), (2, "off"), (3, "off"), (3, "on")]
REQUIRED = set("""initial_hud_absent start_button_verified caption_after_verified clean_close
dashboard_background known_preferences_absent_before_and_after""".split())
TRIAL = REQUIRED | set("""pair hud start_gesture_count visible_hud_proof state_checks max_gap_ms
warmup_ms wall_ms cpu_100ns samples""".split())
GUARDS = set("""exact_archive no_provider same_fixture known_preferences_absent no_capture no_global_input
no_elevation_requested no_game""".split())


class Invalid(ValueError):
    pass


def need(ok, code):
    if not ok:
        raise Invalid(code)


def fields(o, keys, code):
    need(type(o) is dict and o.keys() == set(keys), code)


def integer(n, a, b):
    return type(n) is int and a <= n <= b


def distinct(pairs):
    out = {}
    for key, value in pairs:
        need(key not in out, "DUPLICATE_FIELD")
        out[key] = value
    return out


def reject(_):
    raise Invalid("NONFINITE")


def load(path):
    with open(path, "rb") as f:
        data = f.read(12_001)
    need(0 < len(data) <= 12_000, "SIZE")
    return json.loads(data.decode("utf-8"), object_pairs_hook=distinct, parse_constant=reject)


def spread(values):
    return {"by_pair": values, "median": statistics.median(values), "min": min(values), "max": max(values)}


def verify(o):
    fields(o, "schema protocol status code package runner guards trials".split(), "SCHEMA")
    need(type(o["schema"]) is int and o["schema"] == 1 and o["protocol"] == PROTOCOL, "PROTOCOL")
    need(o["status"] == "complete" and o["code"] == "OK", "INCOMPLETE")
    need(o["package"] == PIN and type(o["package"]["artifact_id"]) is int and
         type(o["package"]["artifact_run"]) is int, "PACKAGE")
    g = o["guards"]
    fields(g, GUARDS, "GUARDS")
    need(all(x is True for x in g.values()), "GUARD_FAILED")
    r = o["runner"]
    fields(r, "run_id image os_build logical_cpus kind".split(), "RUNNER_FIELDS")
    need(integer(r["run_id"], 1, 10**15) and isinstance(r["image"], str) and
         re.fullmatch(r"[0-9]{8}(?:\.[0-9]{1,6}){1,3}",r["image"]) and integer(r["os_build"],26100,40000)
         and integer(r["logical_cpus"],1,128) and r["kind"]=="windows-2025-github-hosted", "RUNNER")
    rows = o["trials"]
    need(type(rows) is list and len(rows) == len(SCHEDULE), "TRIAL_COUNT")
    raw = {}
    for trial, (pair, hud) in zip(rows, SCHEDULE):
        fields(trial, TRIAL, "TRIAL_FIELDS")
        need(type(trial["pair"]) is int and (trial["pair"], trial["hud"]) == (pair, hud), "ORDER")
        need(all(trial[k] is True for k in REQUIRED), "STATE_OR_EXIT")
        on = hud == "on"
        need(integer(trial["start_gesture_count"],int(on),int(on)) and trial["visible_hud_proof"] is on, "GESTURE")
        need(integer(trial["warmup_ms"],8000,9000) and integer(trial["wall_ms"],30000,31000) and
             integer(trial["max_gap_ms"],1,900) and integer(trial["state_checks"],110,165), "DURATION_OR_FOCUS")
        wall = trial["wall_ms"]
        need(integer(trial["cpu_100ns"],0,wall * r["logical_cpus"] * 10_000), "CPU")
        s = trial["samples"]
        need(type(s) is list and len(s) == 6, "SAMPLE_COUNT")
        for i, sample in enumerate(s, 1):
            fields(sample, ["ms", "bytes"], "SAMPLE_FIELDS")
            need(integer(sample["ms"],i*5000,min(i*5000+800,wall)) and
                 integer(sample["bytes"],1,2**40), "SAMPLE")
        raw[(pair,hud)] = (trial["cpu_100ns"]/(100*wall), statistics.median(x["bytes"] for x in s))
    stats = {}
    for i, label in enumerate(("cpu_percent_of_one_logical_core","private_commit_bytes")):
        v = {state: [raw[(pair,state)][i] for pair in (1,2,3)] for state in ("off","on")}
        v["on_minus_off"] = [a-b for a,b in zip(v["on"],v["off"])]
        stats[label] = {state:spread(vals) for state,vals in v.items()}
    return {"protocol":PROTOCOL,"status":"structurally-validated","runner_run_id":r["run_id"],
            "scope":"Rust 0.1.7 non-minimized dashboard behind one owned foreground, system HUD only, main process only",
            "tested_live_capture":False,"tested_game_fps":False,"compared_versions":False,"metrics":stats}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("receipt",type=Path)
    p = parser.parse_args()
    try:
        out = verify(load(p.receipt))
    except Invalid as exc:
        print(json.dumps({"status":"unavailable","code":str(exc)}))
        return 2
    except (OSError,ValueError,TypeError,KeyError,OverflowError,RecursionError):
        print(json.dumps({"status":"unavailable","code":"WIRE"}))
        return 2
    print(json.dumps(out,allow_nan=False,indent=2))
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
