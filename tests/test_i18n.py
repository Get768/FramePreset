"""Locale IDs, complete catalogs, Unicode text and preserved game settings."""
import dataclasses
import tempfile
import tkinter as tk
import unittest
from pathlib import Path
from unittest.mock import patch

from aethertune.configs import ConfigError, ConfigService, inspect_file
from aethertune.i18n import (
    AUTO, DEFAULT, LANGUAGES, Message, Translator, _CATALOG_DIR, _read_catalog,
    exception_text, merge_catalog, placeholders, resolve_language,
)
from aethertune.state import Preferences, sanitize
from aethertune.telemetry import Snapshot
from aethertune.ui import App


class CatalogTests(unittest.TestCase):
    def test_all_catalogs_have_the_same_english_keys_and_named_placeholders(self):
        english=_read_catalog(_CATALOG_DIR / "en-US.json")
        self.assertGreaterEqual(len(english),300)
        self.assertEqual(english,{key:key for key in english})
        self.assertEqual(set(LANGUAGES),{p.stem for p in _CATALOG_DIR.glob("*.json")})
        for tag in LANGUAGES:
            with self.subTest(locale=tag):
                catalog=_read_catalog(_CATALOG_DIR / f"{tag}.json")
                self.assertEqual(set(english),set(catalog))
                self.assertEqual(merge_catalog(english,catalog),catalog)
                for key,translation in catalog.items():
                    self.assertTrue(translation.strip(),key)
                    self.assertEqual(placeholders(key),placeholders(translation),key)
                    self.assertEqual(key.count("\n"),translation.count("\n"),key)
                    self.assertFalse(any(ord(c)<32 and c!="\n" for c in translation),key)
                if tag!=DEFAULT:
                    self.assertGreater(sum(k!=v for k,v in catalog.items()), len(english)*0.9)

    def test_reject_broken_entries_individually(self):
        source={"Data: {x}":"Data: {x}","Next":"Next"}
        for bad in ("Data", "Data: {x!r}", "Data: {x:03d}", "{x.__class__}", "{x[0]}", "{y}", "{x} {x}", "{", "", "\x00{x}"):
            result=merge_catalog(source,{"Data: {x}":bad,"Next":"Weiter","extra":"data"})
            self.assertEqual(result,{"Data: {x}":"Data: {x}","Next":"Weiter"})

    def test_exact_key_fallback_and_literal_parameters(self):
        g=Translator("de")
        self.assertNotEqual(g("Preferences saved."),"Preferences saved.")
        self.assertEqual(g("unregistered diagnostic"),"unregistered diagnostic")
        s=Message("Path not found: {name}",name="literal {item} 未知")
        self.assertIn("literal {item} 未知",g(exception_text(ConfigError(s))))
        self.assertEqual(dataclasses.asdict(Snapshot("error",s))["detail"],str(s))
        nested=Message("{base} {extra}",base=Message("Recorded CSV, not live."),
                       extra=Message("Skipped rows: {count}.",count=12))
        self.assertIn("12",g(nested))
        self.assertNotIn("Recorded CSV",g(nested))

    def test_unicode_reaches_tcl_without_a_display(self):
        interp=tk.Tcl()
        for tag in ("ru","zh-Hans","ja","tr","pl","fr","pt-BR"):
            label=Translator(tag)("Settings")
            interp.call("set","framepreset_settings",label)
            self.assertEqual(interp.call("set","framepreset_settings"),label)

    def test_selection_rejects_malformed_and_uses_matching_system_tags(self):
        cases={"de_DE.UTF-8":"de","ru-RU":"ru","fr-CA":"fr","es_419":"es","pt-PT":"pt-BR",
               "zh-CN":"zh-Hans","zh-SG":"zh-Hans","ja_JP.UTF-8":"ja","tr_TR":"tr","pl-PL":"pl",
               "C.UTF-8":"en-US","zh-Hant-HK":"en-US","zh-TW":"en-US","ko-KR":"en-US",
               "../../ru":"en-US","123":"en-US"}
        for raw,tag in cases.items():
            self.assertEqual(resolve_language(AUTO,(raw,)),tag,raw)
        self.assertEqual(resolve_language(AUTO,("ko-KR","de-DE")),"de")
        self.assertEqual(resolve_language("ja",("de-DE",)),"ja")
        self.assertEqual(resolve_language("../ru",("de-DE",)),DEFAULT)

    def test_migrates_or_rejects_bad_preferences(self):
        self.assertEqual(sanitize({"size":18})["language"],AUTO)
        for raw in (None, {}, [], "../en-US","pl-PL"):
            self.assertEqual(sanitize({"language":raw})["language"],AUTO)
        with tempfile.TemporaryDirectory() as temp:
            path=Path(temp)
            before=Preferences(path)
            before.values.update(language="ja",corner="bottom-left",mode="line")
            before.save()
            after=Preferences(path)
            self.assertEqual(after.values["language"],"ja")
            self.assertEqual(after.values["corner"],"bottom-left")
            self.assertEqual(after.values["mode"],"line")

    def test_language_change_persists_and_renders_and_failure_leaves_previous_state(self):
        with tempfile.TemporaryDirectory() as temp:
            from unittest.mock import Mock
            app=App.__new__(App)
            app.prefs=Preferences(Path(temp))
            app.overlay=Mock()
            app.root=Mock()
            app.navs={name:Mock() for name in ("dashboard","games","tuning","power","osd","backups","settings")}
            app.shell_labels=[]
            app.active="settings"
            app.page=Mock()
            app.capture=Mock()
            app.auto_capture=Mock()
            app.auto_capture.view.return_value=(Mock(),None)
            app.hw_values={}
            app.offline=None
            app.display_paused=False
            app.change_language("zh-Hans")
            self.assertEqual(app.tr.tag,"zh-Hans")
            self.assertEqual(Preferences(Path(temp)).values["language"],"zh-Hans")
            app.page.assert_called_once_with("settings")
            self.assertEqual(app.navs["settings"].configure.call_args.kwargs["text"],"07    "+Translator("zh-Hans")("Settings"))
            with patch.object(app.prefs,"save",side_effect=OSError("test")):
                with self.assertRaises(OSError):
                    app.change_language("pl")
            self.assertEqual(app.tr.tag,"zh-Hans")
            self.assertEqual(app.prefs.values["language"],"zh-Hans")
            self.assertEqual(Preferences(Path(temp)).values["language"],"zh-Hans")

    def test_language_never_changes_config_values_or_preview_bytes(self):
        with tempfile.TemporaryDirectory() as td:
            state=Path(td)
            service=ConfigService(state)
            root, config, engine, gid=service.create_demo("unreal")
            orig=config.read_bytes()
            expected=service.preview(root,config,engine,gid,preset="balanced")
            for tag in ("de","ja","ru"):
                pref=Preferences(state)
                pref.values["language"]=tag
                pref.save()
                plan=service.preview(root,config,engine,gid,preset="balanced")
                self.assertEqual(expected.diff,plan.diff)
                self.assertEqual(expected.after_sha256,plan.after_sha256)
                self.assertEqual(config.read_bytes(),orig)
                self.assertEqual(Preferences(state).values["language"],tag)

    def test_read_only_file_summary_localizes_prose_not_keys_or_values(self):
        with tempfile.TemporaryDirectory() as td:
            path=Path(td)/"test.json"
            original=b'{"graphics":{"ShadowQuality":"high","ScreenWidth":1920},"secret":"never show"}'
            path.write_bytes(original)
            english=inspect_file(path)
            other=inspect_file(path,Translator("ja"))
            self.assertNotEqual(english,other)
            self.assertIn("ShadowQuality: high",other)
            self.assertIn("ScreenWidth: 1920",other)
            self.assertNotIn("never show",other)
            self.assertEqual(path.read_bytes(),original)
