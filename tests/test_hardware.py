import os
import unittest
from unittest.mock import patch
from aethertune import hardware as hw


class HardwareTests(unittest.TestCase):
    def test_cpu_uses_total_including_idle(self):
        self.assertEqual(hw._usage((30,70,20),(70,140,50)), 60)
        self.assertIsNone(hw._usage(None, (1,1,1)))
        self.assertIsNone(hw._usage((1,2,3),(1,2,3)))
        self.assertIsNone(hw._usage((1,5,3),(0,9,9)))
        self.assertIsNone(hw._usage((1,5,3),(8,7,5)))

    def test_native_ram_math_and_poll(self):
        vals=iter([(0,50,10),(10,75,25)])
        with patch.object(hw,"_times",side_effect=lambda:next(vals)), patch.object(hw,"_memory",return_value=(5,16)):
            h=hw.HardwareSampler()
            h._next=float("inf")
            self.assertIsNone(h.sample()["cpu_percent"])
            self.assertEqual(h.sample(),{"cpu_percent":75, "ram_used_gib":5,"ram_total_gib":16})

    def test_cim_static_rows_no_false_channel_or_vram_overflow(self):
        x={"gpu":[{"Name":"GPU X","DriverVersion":"1.0","CurrentHorizontalResolution":1920,
                   "CurrentVerticalResolution":1080,"CurrentRefreshRate":144}],
           "cpu":[{"Name":"CPU X","NumberOfCores":8,"NumberOfLogicalProcessors":16}],
           "ram":[{"ConfiguredClockSpeed":3200,"Capacity":16*hw.GIB}],
           "disk":[{"FriendlyName":"disk","MediaType":4,"BusType":17,"Size":1024*hw.GIB}]}
        s=" ".join(row[-1] for row in hw._inventory(x,[("GPU X",12*hw.GIB,16*hw.GIB)],16))
        for needle in ["12.00 GiB","8 / 16","144 Hz","3200","SSD · NVMe","does not prove"]: self.assertIn(needle,s)
        self.assertNotIn("dual-channel mode enabled",s)

    def test_sensor_names_units_and_ambiguity(self):
        def row(n,t,i,v): return {"Name":n,"SensorType":t,"Identifier":i,"Value":v}
        cpu=row("CPU Package","Temperature","/intelcpu/0/temperature/0",53)
        gpu=row("GPU Core","Temperature","/gpu-nvidia/0/temperature/0",61.5)
        vram=row("GPU Memory Used","SmallData","/gpu-nvidia/0/smalldata/1",2048)
        bad=row("GPU Core","Load","/gpu-nvidia/0/load/0",320)
        self.assertEqual(hw._sensors([cpu,gpu,vram,bad]),{"cpu_temp_c":53,"gpu_temp_c":61.5,"vram_used_gib":2})
        self.assertNotIn("gpu_temp_c",hw._sensors([gpu,gpu]))
        self.assertNotIn("cpu_temp_c",hw._sensors([row("CPU Package","Temperature","/other",30)]))
        self.assertEqual(hw._sensors(None),{})

    @unittest.skipIf(os.name=="nt","Non-Windows fallback only")
    def test_portable_no_guessed_windows_values(self):
        self.assertTrue(hw.inspect_system())
        self.assertEqual(hw.HardwareSampler().sample(),dict(cpu_percent=None,ram_used_gib=None,ram_total_gib=None))

    def test_pressure_hints_require_time_and_evidence(self):
        row={"cpu_percent":99,"ram_total_gib":10,"ram_used_gib":9.2}
        enough=[(i,row) for i in range(12)]
        self.assertEqual(len(hw.pressure_hints(enough)),2)
        self.assertEqual(hw.pressure_hints(enough[:3]),[])
        self.assertEqual(hw.pressure_hints([(0,row),(40,row)]),[])
        self.assertEqual(hw.pressure_hints([(i,{"cpu_percent":None}) for i in range(15)]),[])
