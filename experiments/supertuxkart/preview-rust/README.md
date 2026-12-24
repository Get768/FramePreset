# SuperTuxKart 1.5 render-scale preview (Rust experiment)

This is an isolated crate, not part of the FramePreset binary or installer. It accepts a bounded UTF-8 copy of a version 8 configuration and returns the original scale and proposed bytes. It neither discovers installations nor opens, writes, or restores files. Exact game identity and availability of the supported rendering mode are separate Windows checks.

The only candidate change is the existing unescaped `Video/scale_rtts_factor` value when `enable_dynamic_lights` is literally `true`. Balanced targets 0.85 and Performance targets 0.70. Neither preset raises an existing scale. Formatting, comments, BOM, and unrelated content are preserved. Unknown declarations, namespaced elements and attributes, ambiguous profiles, processing instructions, and DTDs are refused. This is intentionally narrower than a general XML editor.

Run `cargo test --locked` from this directory. The tests use synthetic configs; they do not prove that the game loaded the value, that an update can be rolled back, or that frame rate changes.

References: [SuperTuxKart 1.5 config writer](https://github.com/supertuxkart/stk-code/blob/1.5/src/config/user_config.cpp), [roxmltree](https://github.com/RazrFalcon/roxmltree) (MIT OR Apache-2.0), [memchr](https://github.com/BurntSushi/memchr) (MIT OR Unlicense).
