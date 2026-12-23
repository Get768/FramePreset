"""Local interface catalogs, stable locale IDs and safe named interpolation."""
from __future__ import annotations

from collections import Counter
import ctypes
from functools import lru_cache
import json
import locale
import os
from pathlib import Path
import re
from string import Formatter

DEFAULT = "en-US"
AUTO = "auto"
# Autonyms make the picker usable even if the current language is unfamiliar.
LANGUAGES = {
    "en-US": "English",
    "ru": "Русский",
    "es": "Español",
    "pt-BR": "Português (Brasil)",
    "de": "Deutsch",
    "fr": "Français",
    "zh-Hans": "简体中文",
    "ja": "日本語",
    "tr": "Türkçe",
    "pl": "Polski",
}
_PREFERRED = {tag.split("-")[0]: tag for tag in LANGUAGES}
_CATALOG_DIR = Path(__file__).with_name("locales")
_FIELD = re.compile(r"[A-Za-z_][A-Za-z0-9_]*\Z")
_FORMATTER = Formatter()


def placeholders(text: str) -> Counter:
    """Require simple names, without attributes, subscripts or conversions."""
    fields = Counter()
    for _, field, spec, conv in _FORMATTER.parse(text):
        if field is not None:
            if not _FIELD.fullmatch(field) or spec or conv:
                raise ValueError(f"Unsafe format field: {field!r}")
            fields[field] += 1
    return fields


def _unique_pairs(pairs):
    out = {}
    for key, value in pairs:
        if key in out:
            raise ValueError(f"Duplicate catalog message: {key!r}")
        out[key] = value
    return out


def _read_catalog(path: Path) -> dict[str, str]:
    with path.open("rb") as stream:
        raw = stream.read(256 * 1024 + 1)
    if len(raw) > 256 * 1024:
        raise ValueError("Catalog is too large")
    catalog = json.loads(raw.decode("utf-8"), object_pairs_hook=_unique_pairs)
    if not isinstance(catalog, dict) or not all(isinstance(s, str) for s in catalog.values()):
        raise ValueError("Expected a mapping of message strings")
    return catalog


def merge_catalog(reference: dict[str, str], catalog: dict[str, str]) -> dict[str, str]:
    """An invalid entry cannot hide another valid translation."""
    merged = dict(reference)
    for key, value in catalog.items():
        if key not in reference or not isinstance(value, str) or not value.strip() or "\0" in value:
            continue
        try:
            if placeholders(value) == placeholders(reference[key]):
                merged[key] = value
        except ValueError:
            continue
    return merged


@lru_cache(maxsize=len(LANGUAGES) + 1)
def _load(tag: str) -> dict[str, str]:
    try:
        english = {key:key for key in _read_catalog(_CATALOG_DIR / f"{DEFAULT}.json")}
    except (OSError, ValueError):
        english = {}
    if tag == DEFAULT:
        return english
    try:
        local = _read_catalog(_CATALOG_DIR / f"{tag}.json")
    except (OSError, ValueError):
        return english
    return merge_catalog(english, local)


def language_tag(raw: object) -> str | None:
    if not isinstance(raw, str) or len(raw) > 96:
        return None
    raw = raw.strip().split(".", 1)[0].split("@", 1)[0].replace("_", "-").lower()
    parts = raw.split("-")
    if not parts or not all(p.isascii() and p.isalnum() for p in parts):
        return None
    primary = parts[0]
    # Do not silently substitute Simplified Chinese for a Traditional locale.
    if primary == "zh" and {"hant", "hk", "mo", "tw"}.intersection(parts):
        return None
    return _PREFERRED.get(primary)


def _windows_ui_languages() -> tuple[str, ...]:
    get_languages = ctypes.windll.kernel32.GetUserPreferredUILanguages
    get_languages.argtypes = [ctypes.c_ulong, ctypes.POINTER(ctypes.c_ulong),
                              ctypes.POINTER(ctypes.c_wchar), ctypes.POINTER(ctypes.c_ulong)]
    get_languages.restype = ctypes.c_int
    count, size = ctypes.c_ulong(), ctypes.c_ulong()
    flag = 0x8  # MUI_LANGUAGE_NAME
    if not get_languages(flag, ctypes.byref(count), None, ctypes.byref(size)) or not 1 < size.value <= 4096:
        return ()
    buf = ctypes.create_unicode_buffer(size.value)
    if not get_languages(flag, ctypes.byref(count), buf, ctypes.byref(size)):
        return ()
    return tuple(value for value in buf[:].split("\0") if value)


def system_languages() -> tuple[str | None, ...]:
    if os.name == "nt":
        try:
            languages = _windows_ui_languages()
            if languages:
                return languages
        except (AttributeError, OSError):
            pass
        try:
            get_locale = ctypes.windll.kernel32.GetUserDefaultLocaleName
            get_locale.argtypes = [ctypes.POINTER(ctypes.c_wchar), ctypes.c_int]
            get_locale.restype = ctypes.c_int
            buf = ctypes.create_unicode_buffer(85)
            if get_locale(buf, len(buf)) > 1:
                return (buf.value,)
        except (AttributeError, OSError):
            pass
    values = tuple(os.environ.get(k) for k in ("LC_ALL", "LC_MESSAGES", "LANG"))
    try:
        # A nonempty POSIX locale environment is authoritative, even if unsupported.
        return (next(v for v in values if v),)
    except StopIteration:
        try:
            return (locale.getlocale()[0],)
        except (ValueError, TypeError):
            return ()


def resolve_language(preference: object, system: tuple[str | None, ...] | None = None) -> str:
    if isinstance(preference, str) and preference in LANGUAGES:
        return preference
    if preference != AUTO and preference is not None:
        return DEFAULT
    return next((tag for raw in (system_languages() if system is None else system)
                 if (tag := language_tag(raw)) is not None), DEFAULT)


class Message(str):
    """Keep English string behavior for logs/tests while retaining localizable fields."""
    def __new__(cls, template: str, **fields):
        out = super().__new__(cls, template.format(**fields))
        out.template = template
        out.fields = fields
        return out

    def __deepcopy__(self, _memo):
        return self


def exception_text(error):
    # Backend typed messages inherit str and survive normal exception propagation.
    if isinstance(error, BaseException) and error.args and isinstance(error.args[0], Message):
        return error.args[0]
    if isinstance(error, OSError) and error.strerror == "Windows could not safely replace the file":
        return error.strerror
    return error if isinstance(error, Message) else str(error)


class Translator:
    def __init__(self, preference: str = AUTO, *, system: tuple[str | None, ...] | None = None):
        self.tag = resolve_language(preference, system)
        self.catalog = _load(self.tag)

    def __call__(self, text: str, **fields) -> str:
        if isinstance(text, Message):
            fields = text.fields
            text = text.template
        translation = self.catalog.get(text, text)
        if not fields:
            return translation
        values = {key: self(val) if isinstance(val, Message) else val for key, val in fields.items()}
        return translation.format(**values)
