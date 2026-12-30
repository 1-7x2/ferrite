import difflib
import json

VERSION = "0.2"


class FerriteError(Exception):
    def __init__(self, code, message, line, col, why="", fix="", rule=""):
        super().__init__(message)
        self.code, self.message = code, message
        self.line, self.col = line, col
        self.why, self.fix, self.rule = why, fix, rule

    def render(self, path, source):
        lines = source.splitlines()
        src = lines[self.line - 1] if 0 < self.line <= len(lines) else ""
        pad = " " * (self.col - 1)
        numw = len(str(self.line))
        out = [f"error[{self.code}]: {self.message}",
               f"{' ' * numw}--> {path}:{self.line}:{self.col}",
               f"{' ' * numw} |",
               f"{self.line} | {src}",
               f"{' ' * numw} | {pad}^"]
        if self.why:
            out.append(f"{' ' * numw} = why: {self.why}")
        if self.fix:
            out.append(f"{' ' * numw} = fix: {self.fix}")
        if self.rule:
            out.append(f"{' ' * numw} = rule: SPEC.md {self.rule}")
        return "\n".join(out)

    def to_json(self, path):
        return json.dumps({"code": self.code, "file": path, "line": self.line,
                           "col": self.col, "message": self.message,
                           "why": self.why, "fix": self.fix, "rule": self.rule})

def suggest(name, candidates):
    hits = difflib.get_close_matches(name, list(candidates), n=3, cutoff=0.55)
    return f" did you mean: {', '.join(hits)}?" if hits else ""

