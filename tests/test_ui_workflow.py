"""App handlers exercised without GUI rendering, using only private disposable samples."""
import tempfile,unittest
from pathlib import Path
from unittest.mock import patch
from aethertune.workbench import WorkbenchPages
from aethertune.configs import ConfigService
from aethertune.i18n import Translator
class LocalUI(WorkbenchPages):
 def __init__(self,dir):
    self.root=self
    self.tr=Translator("en-US")
    self.service=ConfigService(Path(dir));self.views=[];self.last=None;self.prepared=None
 def notice(self,s):self.last=s
 def page(self,s): self.views.append(s)
 def error(self,e):raise AssertionError(str(e))
 def after_idle(self,fn): pass
class WorkflowTest(unittest.TestCase):
 def test_no_write_without_ui_confirmation(self):
    with tempfile.TemporaryDirectory() as d:
      app=LocalUI(d);app.open_demo("unreal");path=app.target[1]; original=path.read_bytes()
      app.preview_config("max_fps",None);self.assertTrue(app.prepared.changed);self.assertEqual(original,path.read_bytes())
      with patch("aethertune.workbench.messagebox.askyesno",return_value=False):app.commit_config()
      self.assertEqual(original,path.read_bytes());self.assertEqual(app.service.list_backups(),[])
      with patch("aethertune.workbench.messagebox.askyesno",return_value=True):app.commit_config()
      self.assertNotEqual(original,path.read_bytes());rec=app.service.list_backups()[0]
      app.service.restore(rec["id"]);self.assertEqual(original,path.read_bytes())
 def test_consent_is_localized_without_editing_path(self):
    with tempfile.TemporaryDirectory(prefix="FramePreset Sample ") as d:
      app=LocalUI(d);app.tr=Translator("ru");app.open_demo("unreal")
      target=app.target[1];original=target.read_bytes()
      app.preview_config("balanced",None)
      with patch("aethertune.workbench.messagebox.askyesno",return_value=False) as confirm:
        app.commit_config()
      title,body=confirm.call_args.args
      self.assertEqual(title,app.tr("Apply changes?"))
      self.assertNotEqual(title,"Apply changes?")
      self.assertIn(str(target),body)
      self.assertEqual(original,target.read_bytes())
 def test_switch_game_drops_pending_plan(self):
    with tempfile.TemporaryDirectory() as d:
      app=LocalUI(d);app.open_demo("unreal");app.preview_config("max_fps",None);app.open_demo("unity");self.assertIsNone(app.prepared)
