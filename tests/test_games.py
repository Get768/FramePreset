import json
import os
import tempfile
import unittest
from pathlib import Path
from unittest.mock import patch
from aethertune import games


class GamesTests(unittest.TestCase):
    def setUp(self):
        self.tmp=tempfile.TemporaryDirectory()
        self.root=Path(self.tmp.name).resolve()
    def tearDown(self): self.tmp.cleanup()
    def file(self,rel,data=""):
        f=self.root/rel;f.parent.mkdir(parents=True,exist_ok=True);f.write_text(data,encoding="utf-8");return f
    def manifest(self,lib,aid,title,dirname,flags="4"):
        return self.file(f"{lib}/steamapps/appmanifest_{aid}.acf",
           f'"AppState" {{ "appid" "{aid}" "name" "{title}" "installdir" "{dirname}" "StateFlags" "{flags}" }}')

    def test_steam_libraries_dedup_and_reject_traversal_partial(self):
        lib="second/steamapps/common/Example"
        self.file(lib+"/Game_Data/level0")
        self.file(lib+"/UnityPlayer.dll")
        self.file(lib+"/Example.exe")
        self.manifest("second","1234","Пример","Example")
        self.manifest("second","8888","escape","../Example")
        self.manifest("second","9999","partial","Example","2")
        self.file("first/steamapps/libraryfolders.vdf",f'"libraryfolders" {{ "1" {{ "path" {json.dumps(str(self.root/"second"))} }} }}')
        rows=games.discover([self.root/"first",self.root/"second"],include_launchers=False)
        self.assertEqual([(g.game_id,g.engine,g.confidence) for g in rows],[("steam:1234","Unity","high")])

    def test_epic_read_only_known_and_unknown(self):
        p=self.file("egs/MyGame/Binaries/Win64/Sample-Win64-Shipping.exe").parents[3]
        (p/"Engine").mkdir()
        base={"AppName":"sample-id","DisplayName":"Пример Unreal","InstallLocation":str(p),
              "LaunchExecutable":"MyGame/Binaries/Win64/Sample-Win64-Shipping.exe"}
        self.file("manifests/sample.item",json.dumps(base))
        self.file("manifests/incomplete.item",json.dumps(dict(base,bIsIncompleteInstall=True)))
        self.file("manifests/foreign.item",json.dumps(dict(base,LaunchExecutable="../Danger.exe")))
        self.file("manifests/malformed.item","[")
        rows=list(games._epic(self.root/"manifests"))
        self.assertEqual(len(rows),1)
        self.assertEqual((rows[0].engine,rows[0].launcher,rows[0].game_id),("Unreal Engine (4/5)","Epic Games","epic:sample-id"))

    def test_gog_manifest_and_known_anticheat(self):
        p=self.file("gog/MyGame/goggame-12345.info",json.dumps({"gameId":"12345","rootGameId":"12345","name":"Real Title"})).parent
        (p/"EasyAntiCheat").mkdir()
        rows=games.discover([p],include_launchers=False)
        self.assertEqual((len(rows),rows[0].game_id,rows[0].engine,rows[0].protected),(1,"gog:12345","Unknown",True))

    def test_xbox_scoped_config_and_reject_doctype(self):
        p=self.file("XboxGames/Foo/Content/MicrosoftGame.config",'<Game><Identity Name="Studio.Foo"/></Game>').parents[2]
        self.file("XboxGames/Bad/Content/MicrosoftGame.config",'<!DOCTYPE Game><Game><Identity Name="No"/></Game>')
        rows=games.discover([p],include_launchers=False)
        self.assertEqual([x.game_id for x in rows],["xbox:Studio.Foo"])

    def test_folder_unknown_and_context_markers(self):
        p=self.file("alone/Test.exe").parent
        self.file("alone/file.txt","my unity game")
        g=games.discover([p],include_launchers=False)[0]
        self.assertEqual(g.confidence,"unknown");self.assertFalse(g.protected)
        self.file("alone/Game_Data/level0");self.file("alone/UnityPlayer.dll")
        self.assertEqual(games.discover([p],include_launchers=False)[0].engine,"Unity")

    def test_steam_missing_paths_not_invented(self):
        self.manifest("remote","17","Missing","Ghost")
        self.assertEqual(list(games._steam(self.root/"remote")),[])

    def test_os_aware_dedupe_manual_does_not_replace_catalog(self):
        p=self.file("choose/Example.exe").parent
        entry=games.Game("Known",p,"Foo","Unknown","unknown",False,"foo:01")
        with patch.object(games,"_automatic",return_value=iter([entry])):
            self.assertEqual(games.discover([p]),[entry])

    def test_unrelated_software_never_scanned_by_automatic_other_os(self):
        with patch.object(games,"_automatic",side_effect=AssertionError):
            self.assertEqual(games.discover([],include_launchers=False),[])

    def test_no_symlink_traversal(self):
        p=self.file("target/UnityPlayer.dll").parent; self.file("target/X_Data/level0")
        try: (self.root/"link").symlink_to(p,target_is_directory=True)
        except OSError: self.skipTest("symlink permission missing")
        self.assertEqual(games.discover([self.root/"link"],include_launchers=False),[])

    def test_parser_boundaries_and_path_components(self):
        self.assertEqual(games._vdf('"key" { "nested" "x" }'),{"key":{"nested":"x"}})
        self.assertEqual(games._vdf('"key" {'*24),{})
        self.assertEqual(games._vdf('"x"'),{})
        for x in ["C:evil","NUL","..","x/y","more\\data",".","ending."]: self.assertFalse(games._leaf(x),x)


    def test_windows_device_names_on_older_python_without_purepath_method(self):
        class RemovedMethod:
            def __get__(self, _instance, _owner):
                raise AttributeError("PureWindowsPath.is_reserved was removed")

        with patch.object(games.ntpath, "isreserved", None, create=True), patch.object(
            games.PureWindowsPath, "is_reserved", RemovedMethod(), create=True
        ):
            for name in (
                "CON", "PRN.log", "AUX", "nUl  .tar.gz", "CONIN$", "conout$.txt",
                "com1.ini", "LPT9", "COM¹.bin", "Lpt².exe", "LPT³.txt",
                "trailing ", "trailing.", "stream:content", "with\x00nul", "x/y",
            ):
                with self.subTest(name=name):
                    self.assertFalse(games._leaf(name))
            for name in ("Game", "Game 1.2", "conquest", "COM10", "NUL-side.ini", "Казань"):
                with self.subTest(name=name):
                    self.assertTrue(games._leaf(name))

    def test_windows_leaf_delegates_to_ntpath_on_newer_python(self):
        with patch.object(games.ntpath, "isreserved", side_effect=[True, False], create=True) as check:
            self.assertFalse(games._leaf("device.ext"))
            self.assertTrue(games._leaf("Normal game"))
            self.assertFalse(games._leaf("invalid:stream"))
        self.assertEqual([call.args for call in check.call_args_list], [("device.ext",), ("Normal game",)])
