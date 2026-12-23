"""Explicit one-game priority preview and restoration UI (no background selection)."""
from pathlib import Path
import os
import tkinter as tk
from tkinter import filedialog, messagebox

from .i18n import exception_text
from .process_priority import GamePriority, PriorityError, expected_executable, supported_game
from .theme import DIM, RAISED, TEXT, frame, label, readable, select

_PRIORITY_JOB = "game-priority"


class PriorityPages:
    """Small optional mixin, intended for the Game mode page."""

    def _game_priority(self):
        ctrl = getattr(self, "_priority_controller", None)
        if ctrl is None:
            ctrl = self._priority_controller = GamePriority()
        return ctrl

    def page_priority_controls(self):
        panel = self.section(
            "GAME / CPU PRIORITY", "Temporary game priority",
            "Adjust one running Steam game from Normal to Above normal. Supported profiles: Frostpunk 2 and Hollow Knight. No administrator access, affinity changes, or guaranteed FPS gains.",
        )
        if os.name != "nt":
            readable(panel, self.tr("Game process priority is available only on Windows.")).pack(anchor="w", pady=6)
            return
        readable(panel, self.tr(
            "Run the game normally and find its PID in Task Manager → Details. Other apps, elevated games, and protected processes cannot be changed."
        )).pack(anchor="w", pady=5)
        ctrl = self._game_priority()
        pending = ctrl.pending
        if pending is not None:
            preview = pending.preview
            readable(panel, self.tr("Temporary priority session: {name} · PID {pid}", name=preview.name,
                                    pid=preview.pid)).pack(anchor="w", pady=6)
            readable(panel, str(preview.path)).pack(anchor="w")
            self.actions(panel, [
                ("Restore game priority", lambda: self._restore_game_priority(pending), True),
                ("Discard priority session", lambda: self._forget_game_priority(pending), False),
            ])
            return
        eligible = tuple(g for g in self.games if supported_game(g))
        if not eligible:
            readable(panel, self.tr("Scan the game library first. Only the two supported Steam profiles are eligible.")).pack(anchor="w", pady=6)
            self.actions(panel, [("Game library", lambda: self.page("games"), False)])
            return

        picker = select(panel, tk.StringVar(value=""),
                        tuple(f"{g.name} · {g.path}" for g in eligible), 68)
        picker.pack(anchor="w", fill="x", pady=(5,4))
        # ttk.Combobox has no initial selected row; there is never a default game or PID.
        exe_var = tk.StringVar(value="")
        file_label = readable(panel, "")
        file_label.pack(anchor="w", pady=4)
        line = frame(panel)
        line.pack(fill="x", pady=3)
        label(line, self.tr("Game PID"), fg=DIM).pack(side="left", padx=(0,8))
        pid = tk.StringVar(value="")
        tk.Entry(line, textvariable=pid, width=12, bg=RAISED, fg=TEXT,
                 insertbackground=TEXT, relief="flat").pack(side="left", ipady=5)

        def selection():
            index = picker.current()
            if 0 <= index < len(eligible):
                return eligible[index]
            self.notice("Choose a supported Steam game first.")
            return None

        def reset(_event):
            exe_var.set("")
            file_label.configure(text="")
            pid.set("")
        picker.bind("<<ComboboxSelected>>", reset)

        def choose():
            game = selection()
            if game is None:
                return
            expected = expected_executable(game)
            path = filedialog.askopenfilename(parent=self.root,
                                              title=self.tr("Choose the game executable"),
                                              initialdir=str(expected.parent), initialfile=expected.name,
                                              filetypes=[(self.tr("Windows EXE"), "*.exe")])
            if path:
                exe_var.set(path)
                file_label.configure(text=path)

        def review():
            game = selection()
            if game is not None:
                self._review_game_priority(game, exe_var.get(), pid.get())

        self.actions(panel, [("Choose game executable…", choose, False),
                             ("Review priority change", review, True)])

    def _review_game_priority(self, game, executable, pid_text):
        if _PRIORITY_JOB in self.jobs:
            return
        if not executable:
            self.notice("Choose the game executable before reviewing priority.")
            return
        if (not isinstance(pid_text, str) or not 1 <= len(pid_text) <= 10
                or not pid_text.isascii() or not pid_text.isdecimal()):
            self.notice("Enter the process ID of the selected running game.")
            return
        ctrl = self._game_priority()
        p = Path(executable)
        pid = int(pid_text)
        def confirm(preview):
            # A user may navigate elsewhere while verification is running.
            if self.active != "power" or self.closing:
                return
            text = self.tr(
                "Change CPU scheduling for {name} (PID {pid}) from Normal to Above normal?\n{path}\nOnly this process is affected. Restarting it clears this change.",
                name=preview.name, pid=preview.pid, path=str(preview.path),
            )
            if not messagebox.askyesno(self.tr("Apply temporary priority?"), text, parent=self.root):
                self.notice("Priority unchanged.")
                return
            def change():
                try:
                    return ctrl.apply(preview, confirmed=True), None
                except (PriorityError, OSError) as exc:
                    return None, exc
            def applied(result):
                _receipt, error = result
                self.rerender("power")
                if error is not None:
                    self.error(error)
                else:
                    self.notice("Game priority set to Above normal for this process.")
            self.job(_PRIORITY_JOB, change, applied)
        self.job(_PRIORITY_JOB, lambda: ctrl.preview(game, p, pid), confirm)

    def _restore_game_priority(self, receipt):
        if _PRIORITY_JOB in self.jobs:
            return
        if not messagebox.askyesno(self.tr("Restore game priority?"),
                                   self.tr("Restore Normal priority only if this exact game process still matches the temporary session?"),
                                   parent=self.root):
            return
        def restored(changed):
            self.rerender("power")
            self.notice("Game priority restored or already Normal." if changed else "The game exited; no process was changed.")
        self.job(_PRIORITY_JOB, lambda: self._game_priority().restore(receipt), restored)

    def _forget_game_priority(self, receipt):
        if _PRIORITY_JOB in self.jobs:
            return
        if not messagebox.askyesno(self.tr("Discard priority session?"),
                                   self.tr("Discard only FramePreset's session record? This does not change the game's current priority."),
                                   parent=self.root):
            return
        try:
            self._game_priority().forget(receipt, confirmed=True)
            self.rerender("power")
            self.notice("Priority session discarded. No process was changed.")
        except PriorityError as e:
            self.error(e)

    def priority_close(self):
        """Close hook. Attempt owned restoration, with no administrator flow."""
        if _PRIORITY_JOB in self.jobs:
            self.notice("Wait for the game priority operation before closing FramePreset.")
            return False
        controller = getattr(self, "_priority_controller", None)
        recent = controller.pending if controller else None
        if recent is not None:
            try:
                controller.restore(recent)
            except (OSError, PriorityError) as e:
                if self.qa:
                    return False
                return messagebox.askyesno(
                    self.tr("Exit without restoring game priority?"),
                    self.tr("FramePreset could not confirm priority restoration. Restart the game to clear the temporary priority change.")
                    + "\n" + self.tr(exception_text(e)), parent=self.root,
                )
        return True
