
class N:
    def __init__(self, kind, line, col, **kw):
        self.kind, self.line, self.col = kind, line, col
        self.__dict__.update(kw)
    def __repr__(self):
        return f"N({self.kind})"


INT, FLOAT, BOOL, STR, UNIT, RANGE = ("Int",), ("Float",), ("Bool",), ("Str",), ("Unit",), ("Range",)
UNKNOWN = ("Unknown",)
def LIST(t): return ("List", t)
def MAYBE(t): return ("Maybe", t)
def MAP(k, v): return ("Map", k, v)
def USER(name): return ("User", name)

def tstr(t):
    if t[0] == "List":
        return f"List<{tstr(t[1])}>"
    if t[0] == "Maybe":
        return f"Maybe<{tstr(t[1])}>"
    if t[0] == "Map":
        return f"Map<{tstr(t[1])}, {tstr(t[2])}>"
    if t[0] == "Unknown":
        return "_"
    return t[0] if t[0] != "User" else t[1]

def rtype(t):
    if t[0] == "List":
        return f"Vec<{rtype(t[1])}>"
    if t[0] == "Maybe":
        return f"Option<{rtype(t[1])}>"
    if t[0] == "Map":
        return f"std::collections::BTreeMap<{rtype(t[1])}, {rtype(t[2])}>"
    return {"Int": "i64", "Float": "f64", "Bool": "bool", "Str": "String",
            "Unit": "()"}.get(t[0]) or t[1]

def is_copy(t):
    return t[0] in ("Int", "Float", "Bool", "Unit")

def comparable(t):
    if t[0] in ("Int", "Float", "Bool", "Str"):
        return True
    if t[0] in ("List", "Maybe"):
        return t[1] == UNKNOWN or comparable(t[1])
    return False

def has_unknown(t):
    if t == UNKNOWN:
        return True
    if t[0] in ("List", "Maybe"):
        return has_unknown(t[1])
    if t[0] == "Map":
        return has_unknown(t[1]) or has_unknown(t[2])
    return False

def rust_str(s):
    out = []
    for ch in s:
        if ch == '"': out.append('\\"')
        elif ch == "\\": out.append("\\\\")
        elif ch == "\n": out.append("\\n")
        elif ch == "\r": out.append("\\r")
        elif ch == "\t": out.append("\\t")
        elif ord(ch) < 32: out.append(f"\\u{{{ord(ch):x}}}")
        else: out.append(ch)
    return '"' + "".join(out) + '"'


BUILTIN_CTORS = {"Int": (INT, "0i64"), "Float": (FLOAT, "0.0f64"),
                 "Bool": (BOOL, "false"), "Str": (STR, "String::new()")}

class Binding:
    def __init__(self, ty, mut, line, is_param=False):
        self.ty, self.mut, self.line, self.is_param = ty, mut, line, is_param
        self.moved = False
        self.moved_line = None

