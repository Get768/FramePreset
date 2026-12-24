"""Private in-memory SuperTuxKart 1.5 config preview; no file API."""
import re
from xml.parsers import expat

_LIMIT = 256 * 1024
_NAME = rb"[A-Za-z_][A-Za-z0-9_.-]*"
_ATTR = re.compile(rb"[ \t\r\n]+(" + _NAME + rb")[ \t\r\n]*=[ \t\r\n]*(['\"])(.*?)\2", re.S)
_START = re.compile(rb"<" + _NAME)
_END = re.compile(rb"[ \t\r\n]*/?>")
_FIELD = b"scale_rtts_factor"
_LEVELS = {"balanced": b"0.85", "performance": b"0.70"}

def preview(config: bytes, preset: str) -> tuple[str, bytes]:
    """Return original value and exact proposed bytes, or refuse unfamiliar input."""
    if type(config) is not bytes or not 1 <= len(config) <= _LIMIT:
        raise ValueError("config outside size budget")
    if preset not in _LEVELS:
        raise ValueError("unknown preset")
    config.decode("utf-8-sig")
    parser = expat.ParserCreate(encoding="UTF-8")
    stack = []
    video_seen = False
    span = None
    elements = 0

    def reject(*_):
        raise ValueError("unsupported XML declaration or directive")

    def declaration(version, encoding, _):
        if version != "1.0" or (encoding is not None and encoding.lower() != "utf-8"):
            reject()

    def start(name, attrs):
        nonlocal span, video_seen, elements
        elements += 1
        if elements > 4096 or len(stack) >= 32:
            raise ValueError("XML structure outside budget")
        if not stack and (name != "stkconfig" or attrs.get("version") != "8"):
            raise ValueError("not a supported SuperTuxKart config")
        if stack == ["stkconfig"] and name == "Video":
            if video_seen or attrs.get("enable_dynamic_lights") != "true":
                raise ValueError("ambiguous Video group or advanced renderer disabled")
            video_seen = True
            at = _START.match(config, parser.CurrentByteIndex).end()
            while not _END.match(config, at):
                raw = _ATTR.match(config, at)
                if raw is None:
                    raise ValueError("unknown Video attribute syntax")
                if raw[1] == _FIELD:
                    if span is not None or not re.fullmatch(rb"(?:0\.\d{1,8}|1(?:\.0{1,8})?)", raw[3]):
                        raise ValueError("unrecognized render scale")
                    if not 0 < float(raw[3]) <= 1:
                        raise ValueError("render scale outside range")
                    span = raw.span(3)
                at = raw.end()
        stack.append(name)

    parser.StartElementHandler = start
    parser.EndElementHandler = lambda _: stack.pop()
    parser.StartDoctypeDeclHandler = reject
    parser.EntityDeclHandler = reject
    parser.ExternalEntityRefHandler = reject
    parser.ProcessingInstructionHandler = reject
    parser.XmlDeclHandler = declaration
    try:
        parser.Parse(config, True)
    except expat.ExpatError as exc:
        raise ValueError("malformed XML") from exc
    if span is None:
        raise ValueError("render scale missing")
    left, right = span
    old = config[left:right]
    new = _LEVELS[preset]
    if float(new) >= float(old):
        return old.decode("ascii"), config  # Never increase render scale.
    return old.decode("ascii"), config[:left] + new + config[right:]
