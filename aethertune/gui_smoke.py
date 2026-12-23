"""Short desktop launch check with isolated preferences and no external processes."""
from pathlib import Path
import tempfile

from .i18n import LANGUAGES
from .state import Preferences
from .ui import App, COPY, NAV


def _check(condition: bool, detail: str):
    if not condition:
        raise RuntimeError(detail)


def run(root):
    errors=[]
    root.report_callback_exception=lambda _,error,tb: errors.append(error.with_traceback(tb))
    with tempfile.TemporaryDirectory(prefix="framepreset-gui-") as directory:
        base=Path(directory)
        app=App(root,base,qa=True)
        try:
            root.update()
            for index,tag in enumerate(LANGUAGES,1):
                app.page("settings")
                app.page_widgets["language_picker"].current(index)
                app.page_widgets["save_preferences"].invoke()
                root.update()
                _check(app.tr.tag==tag and Preferences(base).values["language"]==tag, f"Could not switch to {tag}")
                _check(root.title()==app.tr("FramePreset · graphics settings and FPS"), f"Window title did not change for {tag}")
                _check(app.navs["settings"].cget("text").endswith(app.tr("Settings")), f"Sidebar did not change for {tag}")
                for key,_,_ in NAV:
                    app.page(key)
                    root.update()
                    labels=[w.cget("text") for w in app.content.winfo_children() if w.winfo_class()=="Label"]
                    _check(app.tr(COPY[key][1]) in labels, f"Missing page title for {tag}: {key}")
                    _check(app.content.winfo_width()>350, f"Page layout unavailable for {tag}: {key}")
            if errors:
                raise RuntimeError("A Tk callback failed") from errors[0]
        finally:
            app.close()
