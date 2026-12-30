
class N:
    def __init__(self, kind, line, col, **kw):
        self.kind, self.line, self.col = kind, line, col
        self.__dict__.update(kw)
    def __repr__(self):
        return f"N({self.kind})"


INT, FLOAT, BOOL, STR, UNIT, RANGE = ("Int",), ("Float",), ("Bool",), ("Str",), ("Unit",), ("Range",)
def LIST(t): return ("List", t)
def USER(name): return ("User", name)

def tstr(t):
    if t[0] == "List":
        return f"List<{tstr(t[1])}>"
    return t[0] if t[0] != "User" else t[1]

def rtype(t):
    return {"Int": "i64", "Float": "f64", "Bool": "bool", "Str": "String",
            "Unit": "()"}.get(t[0]) or (f"Vec<{rtype(t[1])}>" if t[0] == "List" else t[1])

def is_copy(t):
    return t[0] in ("Int", "Float", "Bool", "Unit")

def comparable(t):
    if t[0] in ("Int", "Float", "Bool", "Str"):
        return True
    if t[0] == "List":
        return comparable(t[1])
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

