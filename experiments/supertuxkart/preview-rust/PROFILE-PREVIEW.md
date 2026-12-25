# Preview two explicitly selected inputs on Windows

`preview_staged_executable_and_profile_copy` checks the staged AMD64
executable from the [SuperTuxKart 1.5 portable release][release], then
reads a separately selected local `config.xml` copy through a bounded,
read-only handle. The experiment returns just the current, Balanced and
Performance scale values. It never writes the profile, returns its raw XML,
searches for other profiles, starts a process, or grants permission to apply
a preset.

These two selections are independent. Matching the executable and profile
format cannot establish that the real game created or will use the profile,
or that a renderer actually honors the scale. This is not a GUI chooser,
gameplay result or release gate for applying changes.

[release]: https://github.com/supertuxkart/stk-code/releases/tag/1.5
