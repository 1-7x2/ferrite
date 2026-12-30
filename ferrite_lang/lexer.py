from dataclasses import dataclass

from .diagnostics import FerriteError


KEYWORDS = {"fn", "let", "mut", "return", "if", "else", "while", "for", "in",
            "break", "continue", "struct", "enum", "match", "throws", "throw",
            "try", "catch", "and", "or", "not", "true", "false"}
SYMBOLS = ["->", "=>", "==", "!=", "<=", ">=", "{", "}", "(", ")", "[", "]",
           ",", ":", ".", "=", "<", ">", "+", "-", "*", "/", "%"]

@dataclass
class Tok:
    kind: str
    val: str
    line: int
    col: int

def lex(src, path):
    if src.startswith("\ufeff"):
        src = src[1:]
    toks, i, line, col = [], 0, 1, 1
    n = len(src)
    while i < n:
        c = src[i]
        if c == "\n":
            i += 1; line += 1; col = 1; continue
        if c in " \t\r":
            i += 1; col += 1; continue
        if c == "#":
            while i < n and src[i] != "\n":
                i += 1
            continue
        if c.isalpha() or c == "_":
            j = i
            while j < n and (src[j].isalnum() or src[j] == "_"):
                j += 1
            word = src[i:j]
            kind = word if word in KEYWORDS else "ident"
            toks.append(Tok(kind, word, line, col))
            col += j - i; i = j; continue
        if c.isdigit():
            j = i
            while j < n and src[j].isdigit():
                j += 1
            isfloat = False
            if j < n and src[j] == "." and j + 1 < n and src[j + 1].isdigit():
                isfloat = True
                j += 1
                while j < n and src[j].isdigit():
                    j += 1
            toks.append(Tok("float" if isfloat else "int", src[i:j], line, col))
            col += j - i; i = j; continue
        if c == '"':
            j, buf = i + 1, []
            escapes = {'"': '"', "\\": "\\", "n": "\n", "r": "\r", "t": "\t"}
            while True:
                if j >= n or src[j] == "\n":
                    raise FerriteError("E001", "unterminated string literal",
                                       line, col, fix='close the string with `"`')
                if src[j] == '"':
                    break
                if src[j] == "\\":
                    if j + 1 >= n or src[j + 1] not in escapes:
                        raise FerriteError("E001", "unknown escape sequence",
                                           line, col + (j - i),
                                           fix=r"allowed escapes: \" \\ \n \r \t")
                    buf.append(escapes[src[j + 1]]); j += 2
                else:
                    buf.append(src[j]); j += 1
            toks.append(Tok("str", "".join(buf), line, col))
            col += j + 1 - i; i = j + 1; continue
        for sym in SYMBOLS:
            if src.startswith(sym, i):
                toks.append(Tok(sym, sym, line, col))
                i += len(sym); col += len(sym)
                break
        else:
            raise FerriteError("E001", f"unexpected character {c!r}", line, col,
                               fix="remove it; Ferrite has no such symbol")
    toks.append(Tok("eof", "", line, col))
    return toks

