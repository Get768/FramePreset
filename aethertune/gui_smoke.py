"""Short desktop launch check with isolated preferences and no external processes."""
from pathlib import Path
import tempfile

from .i18n import LANGUAGES
from .state import Preferences
from .telemetry import Snapshot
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
            app.change_language("en-US")
            app.page("osd")
            app.page_widgets["overlay_toggle"].invoke()
            root.update()
            _check(app.auto_hud_active and app.overlay.window.winfo_viewable(), "One-click HUD did not map")
            # Controlled display input only: no game, process launch, ETW or real sensors.
            sample=Snapshot("live","",42,samples=200,fps=103.2,avg_fps=99.0,low_1=74.0,
                            frame_ms=9.7,history_ms=(9.0,10.0,12.0,9.7))
            app.draw_overlay(sample)
            _check(bool(app.overlay.canvas.find_withtag("frame-trace")), "The HUD did not graph frame samples")
            app.display_paused=True
            app.draw_overlay(sample)
            _check(not app.overlay.canvas.find_withtag("frame-trace"), "Paused HUD exposed old frames")
            app.display_paused=False
            app.offline=Snapshot("offline","",42)
            app.draw_overlay(sample)
            _check(not app.overlay.canvas.find_withtag("frame-trace"), "Recorded CSV escaped into the live HUD")
            app.page_widgets["overlay_toggle"].invoke()
            _check(not app.auto_hud_active and app.overlay.window is None, "One-click HUD did not stop")
            if errors:
                raise RuntimeError("A Tk callback failed") from errors[0]
        finally:
            app.close()
