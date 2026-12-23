"""Offline test corpus. All 'Steam' folders/executables are inert synthetic fixtures."""
import codecs
import json
import os
from pathlib import Path
import tempfile
import unittest
from unittest.mock import patch
from aethertune.configs import ConfigError, ConfigService, MAX_CONFIG, UE_KEYS


class ConfigTests(unittest.TestCase):
    def setUp(self):
        self.temp = tempfile.TemporaryDirectory()
        self.addCleanup(self.temp.cleanup)
        self.base = Path(self.temp.name)
        self.service = ConfigService(self.base/"état")
        self.ctx = self.service.create_demo("unreal")
        self.f = self.ctx[1]

    def _plan(self, preset="potato"):
        return self.service.preview(*self.ctx,preset=preset)

    def test_preview_reads_only_and_presets_different(self):
        original=self.f.read_bytes()
        plans=[self._plan(p) for p in ("potato","max_fps","balanced","visual")]
        self.assertEqual(len({p.after_sha256 for p in plans}),4)
        self.assertIn("-sg.ShadowQuality=2",plans[0].diff)
        self.assertIn("+sg.ShadowQuality=0",plans[0].diff)
        self.assertEqual(self.f.read_bytes(),original)
        self.assertFalse(self.service.store.exists())

    def test_bytes_preserved_unknown_and_unicode_and_eol(self):
        raw=codecs.BOM_UTF16_LE+("; Unicode café\r\n[X]\r\nsg.ShadowQuality = 9\r\n"
            "[ScalabilityGroups]\n  SG.shadowQuality \t= 2 ; preserve comment\n"
            "foreign=keep\r\n; untouched").encode("utf-16-le")
        self.f.write_bytes(raw)
        plan=self.service.preview(*self.ctx,edits={"sg.ShadowQuality":0})
        id_=self.service.apply(plan)
        self.assertEqual(self.f.read_bytes(),raw.replace("= 2 ;".encode("utf-16-le"),"= 0 ;".encode("utf-16-le")))
        self.assertEqual(self.service.list_backups()[0]["id"],id_)
        self.service.restore(id_)
        self.assertEqual(self.f.read_bytes(),raw)
        self.assertTrue(self.service.list_backups()[0]["restored"])

    def test_bom_support(self):
        for bom,codec in ((codecs.BOM_UTF8,"utf-8"),(codecs.BOM_UTF16_BE,"utf-16-be"),
                          (codecs.BOM_UTF32_BE,"utf-32-be"),(codecs.BOM_UTF32_LE,"utf-32-le")):
            raw=bom+"[ScalabilityGroups]\rsg.TextureQuality=1".encode(codec)
            self.f.write_bytes(raw)
            key=self.service.apply(self._plan())
            self.assertEqual(self.f.read_bytes(),bom+"[ScalabilityGroups]\rsg.TextureQuality=0".encode(codec))
            self.service.restore(key)

    def test_invalid_markup_and_duplicates_fail_closed(self):
        for tail in ("sg.ShadowQuality=1\nSG.SHADOWQUALITY=2", "sg.ShadowQuality=abc",
                     "sg.ShadowQuality=2\n[ScalabilityGroups]\n", "sg.ShadowQuality=2\n[broken"):
            self.f.write_text("[ScalabilityGroups]\n"+tail,encoding="utf-8")
            self.assertFalse(self.service.inspect(*self.ctx)["writable"])
            with self.assertRaises(ConfigError): self._plan()

    def test_unrecognized_disabled_values_and_unsupported_files(self):
        plan=self._plan()
        for k,v in (("r.RayTracing",1),("sg.ShadowQuality",True),("sg.ShadowQuality",-1)):
            with self.assertRaises(ConfigError): self.service.preview(*self.ctx,edits={k:v})
        with self.assertRaises(ConfigError): self.service.preview(*self.ctx,preset="not-a-preset")
        ctx=[*self.ctx]; ctx[-1]="steam:999999"
        self.assertFalse(self.service.inspect(*ctx)["writable"])
        ctx=[*self.ctx]; ctx[1]=self.base/"other.ini"
        self.assertFalse(self.service.inspect(*ctx)["writable"])
        self.assertFalse(self.service.store.exists())

    def test_encoding_bounds_and_binary_refused(self):
        for raw in (b"\xff\x01",b"A\x00",b"a"*(MAX_CONFIG+1),b"x\n"*12001):
            self.f.write_bytes(raw)
            with self.assertRaises(ConfigError): self._plan()

    def test_inspect_returns_capabilities_union_for_manual_unity(self):
        ctx=self.service.create_demo("unity")
        i=self.service.inspect(*ctx)
        self.assertEqual(i["presets"],[])
        self.assertEqual(i["limits"]["job-worker-count"][0],1)
        with self.assertRaises(ConfigError): self.service.preview(*ctx,preset="max_fps")

    def test_unity_adds_only_whitelisted_setting_once(self):
        ctx=self.service.create_demo("unity"); path=ctx[1]
        orig=b"# preserve this\nother=7"
        path.write_bytes(orig)
        plan=self.service.preview(*ctx,edits={"job-worker-count":1})
        key=self.service.apply(plan)
        self.assertEqual(path.read_bytes(),orig+b"\njob-worker-count=1")
        self.assertFalse(self.service.preview(*ctx,edits={"job-worker-count":1}).changed)
        self.service.restore(key)
        self.assertEqual(path.read_bytes(),orig)

    def test_stale_preview_and_rollback_conflict_preserve_foreign_edit(self):
        p=self._plan(); original=self.f.read_bytes(); self.f.write_bytes(original+b"; other")
        with self.assertRaises(ConfigError): self.service.apply(p)
        self.assertEqual(self.service.list_backups(),[])
        id_=self.service.apply(self._plan())
        self.f.write_bytes(self.f.read_bytes()+b"\nother=new")
        with self.assertRaises(ConfigError): self.service.restore(id_)
        self.assertTrue(self.f.read_bytes().endswith(b"other=new"))

    def test_tampered_backup_or_metadata_not_restored(self):
        i=self.service.apply(self._plan()); target=self.f.read_bytes()
        folder=self.service.store/i
        (folder/"original.bin").write_bytes(b"bad")
        with self.assertRaises(ConfigError): self.service.restore(i)
        mpath=folder/"record.json"; m=json.loads(mpath.read_bytes())
        m["path"]=str(self.base/"unrelated"); mpath.write_text(json.dumps(m))
        with self.assertRaises(ConfigError): self.service.restore(i)
        self.assertEqual(self.f.read_bytes(),target)
        self.assertFalse((self.base/"unrelated").exists())
        with self.assertRaises(ConfigError): self.service.restore("../outside")

    def test_restore_all_reverse_and_scope(self):
        original=self.f.read_bytes()
        self.service.apply(self._plan("max_fps")); self.service.apply(self._plan("visual"))
        unity=self.service.create_demo("unity")
        unity[1].write_bytes(b"other=2\n")
        self.service.apply(self.service.preview(*unity,edits={"job-worker-count":1}))
        self.assertEqual(self.service.restore_all("demo-unreal"),2)
        self.assertEqual(self.f.read_bytes(),original)
        self.assertIn(b"job-worker-count",unity[1].read_bytes())
        self.assertEqual(self.service.restore_all(),1)
        self.assertEqual(self.service.restore_all(),0)

    def test_restore_all_preflights_conflicts(self):
        self.service.apply(self._plan())
        unity=self.service.create_demo("unity")
        unity[1].write_bytes(b"x=1")
        self.service.apply(self.service.preview(*unity,edits={"job-worker-count":1}))
        self.f.write_bytes(b"conflict"); u=unity[1].read_bytes()
        with self.assertRaises(ConfigError): self.service.restore_all()
        self.assertEqual(self.f.read_bytes(),b"conflict"); self.assertEqual(unity[1].read_bytes(),u)

    def test_failed_replace_original_stays_and_partial_is_not_active(self):
        original=self.f.read_bytes()
        with patch("aethertune.configs._replace",side_effect=OSError("test injected file busy")):
            with self.assertRaises(OSError): self.service.apply(self._plan())
        self.assertEqual(self.f.read_bytes(),original)
        self.assertEqual(self.service.list_backups(),[])
        self.assertEqual(len(list(self.service.store.glob("*/original.bin"))),1)

    def test_restore_intent_write_failure_precedes_target_replace(self):
        original=self.f.read_bytes()
        ident=self.service.apply(self._plan())
        edited=self.f.read_bytes()
        record=self.service.store/ident
        with patch("aethertune.configs._journal_mark",side_effect=OSError("test: intent write failed")), \
             patch("aethertune.configs._replace") as replace:
            with self.assertRaisesRegex(OSError,"intent write failed"):
                self.service.restore(ident)
        replace.assert_not_called()
        self.assertEqual(self.f.read_bytes(),edited)
        self.assertFalse((record/"restore-pending").exists())
        self.assertFalse(self.service.list_backups()[0]["restored"])
        self.service.restore(ident)
        self.assertEqual(self.f.read_bytes(),original)

    def test_failed_replace_with_pending_intent_retries_write(self):
        original=self.f.read_bytes()
        ident=self.service.apply(self._plan())
        edited=self.f.read_bytes()
        record=self.service.store/ident
        with patch("aethertune.configs._replace",side_effect=OSError("test: target replace failed")):
            with self.assertRaisesRegex(OSError,"target replace failed"):
                self.service.restore(ident)
        self.assertTrue((record/"restore-pending").is_file())
        self.assertEqual(self.f.read_bytes(),edited)
        self.assertFalse(self.service.list_backups()[0]["restored"])
        self.service.restore(ident)
        self.assertEqual(self.f.read_bytes(),original)
        self.assertTrue(self.service.list_backups()[0]["restored"])

    def test_failed_completion_write_retries_ledger_only(self):
        from aethertune.configs import _journal_mark
        original=self.f.read_bytes()
        ident=self.service.apply(self._plan())
        def fail_final(path):
            if path.name=="restored":
                raise OSError("test: completion write failed")
            _journal_mark(path)
        with patch("aethertune.configs._journal_mark",side_effect=fail_final):
            with self.assertRaisesRegex(ConfigError,"original bytes were restored"):
                self.service.restore(ident)
        self.assertEqual(self.f.read_bytes(),original)
        self.assertFalse(self.service.list_backups()[0]["restored"])
        with patch("aethertune.configs._replace") as replace:
            self.service.restore(ident)
        replace.assert_not_called()
        self.assertEqual(self.f.read_bytes(),original)
        self.assertTrue(self.service.list_backups()[0]["restored"])

    def test_pending_does_not_certify_foreign_bytes(self):
        from aethertune.configs import _journal_mark
        original=self.f.read_bytes()
        ident=self.service.apply(self._plan())
        def fail_final(path):
            if path.name=="restored":
                raise OSError("test: completion write failed")
            _journal_mark(path)
        with patch("aethertune.configs._journal_mark",side_effect=fail_final):
            with self.assertRaises(ConfigError):
                self.service.restore(ident)
        self.assertEqual(self.f.read_bytes(),original)
        foreign=b"Foreign writer after rollback"
        self.f.write_bytes(foreign)
        with self.assertRaises(ConfigError):
            self.service.restore(ident)
        with self.assertRaisesRegex(ConfigError,"No files were restored"):
            self.service.restore_all()
        self.assertEqual(self.f.read_bytes(),foreign)
        self.assertFalse(self.service.list_backups()[0]["restored"])

    def test_original_bytes_without_intent_are_not_a_successful_restore(self):
        original=self.f.read_bytes()
        ident=self.service.apply(self._plan())
        self.f.write_bytes(original)  # Manually returned to original by another writer.
        with self.assertRaises(ConfigError):
            self.service.restore(ident)
        self.assertEqual(self.f.read_bytes(),original)
        self.assertFalse(self.service.list_backups()[0]["restored"])

    def test_grouped_count_and_retry_after_failed_completion_write(self):
        from aethertune.configs import _journal_mark
        original=self.f.read_bytes()
        older=self.service.apply(self._plan("max_fps"))
        intermediate=self.f.read_bytes()
        newer=self.service.apply(self._plan("visual"))
        def fail_final(path):
            if path.name=="restored":
                raise OSError("test: completion write failed")
            _journal_mark(path)
        with patch("aethertune.configs._journal_mark",side_effect=fail_final):
            with self.assertRaisesRegex(ConfigError,"Restored 1 of 2 entries.*original bytes were restored") as failure:
                self.service.restore_all()
        from aethertune.i18n import Message
        diagnostic=failure.exception.args[0]
        self.assertIsInstance(diagnostic,Message)
        self.assertIsInstance(diagnostic.fields["detail"],Message)
        self.assertEqual(self.f.read_bytes(),intermediate)
        self.assertFalse((self.service.store/older/"restore-pending").exists())
        self.assertTrue((self.service.store/newer/"restore-pending").exists())
        self.assertTrue(all(not row["restored"] for row in self.service.list_backups()))
        self.assertEqual(self.service.restore_all(),2)
        self.assertEqual(self.f.read_bytes(),original)
        self.assertTrue(all(row["restored"] for row in self.service.list_backups()))

    def test_incomplete_marker_is_not_a_valid_completion(self):
        ident=self.service.apply(self._plan())
        edited=self.f.read_bytes()
        (self.service.store/ident/"restored").write_bytes(b"partial")
        self.assertFalse(self.service.list_backups()[0]["restored"])
        with self.assertRaisesRegex(ConfigError,"history entry is damaged"):
            self.service.restore_all()
        self.assertEqual(self.f.read_bytes(),edited)

    def test_noop_and_busy_lock_rejections(self):
        with self.assertRaises(ConfigError):
            self.service.apply(self.service.preview(*self.ctx,edits={"sg.TextureQuality":2}))
        self.service.store.mkdir(parents=True)
        (self.service.store/"busy.lock").write_text("held")
        with self.assertRaises(ConfigError): self.service.apply(self._plan())

    def test_symlink_hardlink_rejected(self):
        other=self.base/"original.ini"; self.f.rename(other)
        try: self.f.symlink_to(other)
        except (OSError,NotImplementedError): self.skipTest("symlink not available")
        with self.assertRaises(ConfigError): self._plan()
        self.f.unlink(); os.link(other,self.f)
        with self.assertRaises(ConfigError): self._plan()

    def steam(self, id_,name, eol="\r\n"):
        apps=self.base/"Steam Library"/"steamapps"
        root=apps/"common"/name; root.mkdir(parents=True,exist_ok=True)
        contents=eol.join(('"AppState"', '{', f'\t"appid"\t"{id_}"', f'\t"installdir"\t"{name}"', '}'))
        # Real Windows-style bytes even when running this fixture on Linux.
        (apps/f"appmanifest_{id_}.acf").write_bytes(contents.encode("utf-8"))
        return root

    def test_steam_manifest_physical_line_endings_and_unique_identity(self):
        for newline in ("\r\n","\n","\r"):
            with self.subTest(line_ending=repr(newline)):
                root=self.steam("367520","Hollow Knight",newline)
                (root/"hollow_knight.exe").write_bytes(b"inert")
                (root/"UnityPlayer.dll").write_bytes(b"inert")
                boot=root/"hollow_knight_Data"/"boot.config"
                boot.parent.mkdir(exist_ok=True)
                boot.write_bytes(b"other=1\r\n")
                ctx=(root,boot,"unity","steam:367520")
                self.assertEqual(self.service.candidates(root,ctx[2],ctx[3]),[boot])
                self.assertTrue(self.service.inspect(*ctx)["writable"])
                acf=root.parent.parent/"appmanifest_367520.acf"
                baseline=acf.read_bytes()
                sep=newline.encode("ascii")
                for extra in (b'"APPID" "367520"',b'"INSTALLDIR" "Hollow Knight"'):
                    acf.write_bytes(baseline[:-1]+extra+sep+b'}')
                    self.assertFalse(self.service.inspect(*ctx)["writable"])
                acf.write_bytes(baseline.replace(b'"367520"',b'"1601580"'))
                self.assertFalse(self.service.inspect(*ctx)["writable"])
                acf.write_bytes(baseline.replace(b'"Hollow Knight"',b'"Different game"'))
                self.assertFalse(self.service.inspect(*ctx)["writable"])
                self.assertEqual(boot.read_bytes(),b"other=1\r\n")

    def test_frostpunk_real_profile_checks_manifest_location_known_marker_and_anti_cheat(self):
        root=self.steam("1601580","Frostpunk2")
        exe=root/"Frostpunk2/Binaries/Win64/Frostpunk2-Win64-Shipping.exe"
        exe.parent.mkdir(parents=True); exe.write_bytes(b"inert synthetic identity leaf")
        appdata=self.base/"local"
        path=appdata/"11bitstudios/Frostpunk2/Steam/Saved/Config/Windows/GameUserSettings.ini"
        path.parent.mkdir(parents=True); path.write_bytes(self.f.read_bytes())
        ctx=(root,path,"Unreal Engine 5","steam:1601580")
        with patch.dict(os.environ,{"LOCALAPPDATA":str(appdata)}):
            self.assertEqual(self.service.candidates(root,ctx[2],ctx[3]),[path])
            ident=self.service.apply(self.service.preview(*ctx,preset="visual"))
            self.service.restore(ident)
            (root/"BattlEye").mkdir()
            self.assertFalse(self.service.inspect(*ctx)["writable"])
            (root/"BattlEye").rmdir()
            exe.unlink(); self.assertFalse(self.service.inspect(*ctx)["writable"])

    def test_hollow_knight_wrong_root_in_manifest_blocked(self):
        root=self.steam("367520","Hollow Knight")
        (root/"hollow_knight.exe").write_bytes(b"inert"); (root/"UnityPlayer.dll").write_bytes(b"inert")
        path=root/"hollow_knight_Data"/"boot.config"; path.parent.mkdir(); path.write_text("x=1")
        ctx=(root,path,"Unity","367520")
        self.assertTrue(self.service.inspect(*ctx)["writable"])
        app=root.parent.parent/"appmanifest_367520.acf"
        app.write_bytes(app.read_bytes().replace(b"Hollow Knight",b"Wrong Folder"))
        self.assertFalse(self.service.inspect(*ctx)["writable"])



class InspectorTests(unittest.TestCase):
    def examine(self, name, content):
        from aethertune.configs import inspect_file
        with tempfile.TemporaryDirectory() as t:
            p=Path(t)/name; p.write_bytes(content.encode("utf-8"))
            before=p.stat().st_mtime_ns
            result=inspect_file(p)
            self.assertEqual(p.stat().st_mtime_ns,before)
            return result

    def test_json_privacy(self):
        r=self.examine("settings.json",'{"graphics":{"ShadowQuality":"high","DLSS":"quality", "ScreenWidth":1920},"password":{"FrameRateLimit":13},"token":"VERY_PRIVATE","path":"private drive","FSR":"SECRET_URL"}')
        for s in ("ShadowQuality: high","DLSS: quality","ScreenWidth: 1920"): self.assertIn(s,r)
        for s in ("13","VERY_PRIVATE","private drive","SECRET_URL","password"): self.assertNotIn(s+"\n" if s=="13" else s,r)

    def test_xml_attributes(self):
        r=self.examine("graphic.xml",'<root><graphics><entry name="FrameRateLimit" value="60"/><TextureQuality>high</TextureQuality><g VSync="on"/></graphics><token><ScreenWidth>2789</ScreenWidth></token></root>')
        for s in ("FrameRateLimit: 60","TextureQuality: high","VSync: on"): self.assertIn(s,r)
        self.assertNotIn("2789",r)

    def test_reject_xml_dtd_xmlstyle_xinclude(self):
        for s in ('<!DOCTYPE root [<!ENTITY e "example">]><root/>','<?xml-stylesheet href="x" type="text/xsl"?><root/>','<root xmlns:xi="http://www.w3.org/2001/XInclude"><xi:include href="local"/></root>'):
            with self.assertRaises(ConfigError): self.examine("s.xml",s)

    def test_yaml_subset(self):
        r=self.examine("settings.yml","graphics:\n  VSync: true\n  ShadowQuality: 'high'\ncredentials:\n  FrameRateLimit: 239")
        self.assertIn("VSync: true",r); self.assertIn("ShadowQuality: high",r); self.assertNotIn("239",r)
        for s in ("graphics: !include private", "graphics:\n - shadow", "graphics: &anchor text","graphics: [high, low]"):
            with self.assertRaises(ConfigError): self.examine("s.yaml",s)

    def test_source_cfg_and_ini_monitor_only(self):
        self.assertIn("fps_max: 144",self.examine("game.cfg",'fps_max "144"\n// private\nrcon_password "not displayed"'))
        r=self.examine("game.ini",'[Graphics]\nsg.ShadowQuality=2 ; comment\n[authentication]\nFPSLimit=287')
        self.assertIn("sg.ShadowQuality: 2",r); self.assertNotIn("287",r)

    def test_ambiguity_and_bad_structures(self):
        with self.assertRaises(ConfigError): self.examine("game.json",'{"FPSLimit":50,"FPSLimit":80}')
        with self.assertRaises(ConfigError): self.examine("s.json","["*30+"0"+"]"*30)
        with self.assertRaises(ConfigError): self.examine("key.txt","unknown")


if __name__=="__main__":
    unittest.main()

