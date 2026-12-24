# SuperTuxKart preset transaction acceptance

A read-only preview is not permission to write a config. A reversible profile
must recheck the selected game's identity, the file identity and exact bytes
at Apply. Its journal must bind the game's format and reproduce the proposed
bytes with that format's planner at recovery time. Reusing the legacy INI
journal for an XML preview is incorrect: the INI planner cannot verify it.
A journal for one format must not be interpreted by another planner.

A closed-game synthetic Linux test used the SuperTuxKart XML planner with a
separate typed journal in a private fixture directory. Both scales applied
and restored the initial bytes exactly. An unchanged proposal did not create
a journal. A snapshot with new file identity was refused even if the bytes
matched, including when simulating the game's atomic replacement on exit.
The previous INI test suite also passed. This is not a Windows or live-game
test and does not add Apply or Undo to the installed application.

Native acceptance needs three separate isolated profiles:

1. Verify the official installation and exact config path. With the game
   closed, check Apply and Undo and compare the retained original bytes.
2. On a copied profile, verify the game's effective renderer and scale. Do
   not use this run as Undo evidence: the game can rewrite its own config.
3. Run a no-edit control and identify which changes the game's normal exit
   makes. If the file identity changed, keep the game's file and the journal;
   do not overwrite a foreign replacement, even if its contents match.

Reference: [SuperTuxKart 1.5 config writer](https://github.com/supertuxkart/stk-code/blob/1.5/src/config/user_config.cpp).
