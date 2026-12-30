from .diagnostics import FerriteError, suggest
from .types import (INT, FLOAT, BOOL, STR, UNIT, LIST, MAYBE, MAP, USER, UNKNOWN,
                    BUILTIN_CTORS, Binding, tstr, rtype, is_copy,
                    comparable, rust_str, has_unknown)


class MatchMixin:
    def ex_match(self, e):
        ty, code = self.expr(e.subject)
        self.concrete(ty, e.subject)
        builtin = False
        if ty[0] == "Maybe":
            ename = "Maybe"
            vdef = {"Some": [ty[1]], "None": []}
            builtin = True
        elif ty[0] == "User" and ty[1] in self.items and self.items[ty[1]].kind == "enum":
            ename = ty[1]
            vdef = dict(self.items[ename].variants)
        else:
            if ty[0] == "Map":
                fix = "use if/else for maps, or `.get(key)` which returns a Maybe you can match"
            elif ty[0] == "List":
                fix = "use if/else for lists; match works on enum values and Maybe"
            else:
                fix = "match works on enum values and Maybe; use if/else for other types"
            raise FerriteError("E025", f"match needs an enum or Maybe value, got {tstr(ty)}", e.line, e.col,
                               fix=fix, rule="§7")
        self.consume(e.subject, ty)
        seen, arm_codes, result_ty = set(), [], None
        has_wild = False
        arm_move_snaps = []
        for (pat, expr_node) in e.arms:
            vname, binds, pline, pcol = pat[0], pat[1], pat[2], pat[3]
            if has_wild:
                raise FerriteError("E028", "arm after `_` is unreachable", pline, pcol,
                                   fix="put the `_ => ...` arm last", rule="§7")
            if vname == "_":
                has_wild = True
                pat_code = "_"
                payload_types = []
            else:
                if pat[4] != ename:
                    raise FerriteError("E010", f"pattern uses `{pat[4]}`, but the value is `{ename}`",
                                       pline, pcol, fix=f"write `{ename}.{vname}`", rule="§7")
                if vname not in vdef:
                    raise FerriteError("E011", f"`{ename}` has no variant `{vname}`", pline, pcol,
                                       fix=(suggest(vname, vdef) or f"variants: {', '.join(vdef)}").strip(),
                                       rule="§4")
                if vname in seen:
                    raise FerriteError("E028", f"duplicate arm for `{ename}.{vname}`", pline, pcol,
                                       fix="each variant appears at most once", rule="§7")
                seen.add(vname)
                payload_types = vdef[vname]
                if len(binds) != len(payload_types):
                    names = ", ".join(f"v{i + 1}" for i in range(len(payload_types)))
                    raise FerriteError("E013",
                                       f"`{ename}.{vname}` has {len(payload_types)} payload(s), pattern binds {len(binds)}",
                                       pline, pcol,
                                       fix=f"write `{ename}.{vname}({names})`" if payload_types else f"write `{ename}.{vname}` with no parentheses",
                                       rule="§7")
                if builtin:
                    pat_code = (f"Some({', '.join(b[0] for b in binds)})" if binds else "None")
                else:
                    pat_code = f"{ename}::{vname}" + (f"({', '.join(b[0] for b in binds)})" if binds else "")
            snap = self.snapshot()
            self.push_scope()
            for (bname, bline, bcol), pty in zip(binds, payload_types):
                self.define(bname, Binding(pty, False, bline), bline, bcol)
            at, ac = self.expr(expr_node)
            self.consume(expr_node, at)
            self.pop_scope()
            if result_ty is None:
                result_ty = at
            else:
                result_ty = self.expect_type(at, result_ty, expr_node, "all match arms must have the same type")
            arm_moves = self.snapshot()
            self.restore(snap)
            arm_move_snaps.append(arm_moves)
            arm_codes.append(f"{pat_code} => ({ac}),")
        for ams in arm_move_snaps:
            self.merge_branch(ams)
        if not has_wild:
            missing = [v for v in vdef if v not in seen]
            if missing:
                stubs = []
                for v in missing:
                    ps = vdef[v]
                    names = ", ".join(f"v{i + 1}" for i in range(len(ps)))
                    stubs.append(f"{ename}.{v}({names}) => ..." if ps else f"{ename}.{v} => ...")
                raise FerriteError("E014", f"match is not exhaustive: missing {', '.join(missing)}",
                                   e.line, e.col,
                                   why="every variant must be handled; there is no implicit default",
                                   fix="add arms: " + ", ".join(stubs) + "   (or a catch-all `_ => ...`)",
                                   rule="§7")
        if result_ty is None:
            result_ty = UNIT
        self.concrete(result_ty, e)
        return result_ty, f"match ({code}) {{ " + " ".join(arm_codes) + " }"

    def ex_structlit(self, e):
        it = self.items.get(e.name)
        if it is None or it.kind != "struct":
            raise FerriteError("E011", f"unknown struct `{e.name}`", e.line, e.col,
                               fix=(suggest(e.name, [k for k, v in self.items.items() if v.kind == "struct"])
                                    or "define it: `struct Name { field: Type }`").strip(),
                               rule="§4")
        want = dict(it.fields)
        got = {f[0]: f for f in e.fields}
        missing = [f for f in want if f not in got]
        unknown = [f for f in got if f not in want]
        if missing or unknown:
            parts = []
            if missing:
                parts.append("missing: " + ", ".join(f"{f}: {tstr(want[f])}" for f in missing))
            if unknown:
                parts.append("unknown: " + ", ".join(unknown) + suggest(unknown[0], want))
            raise FerriteError("E020", f"fields of `{e.name}` do not match its definition",
                               e.line, e.col,
                               why=f"{e.name} has exactly: " + ", ".join(f"{f}: {tstr(t)}" for f, t in it.fields),
                               fix="; ".join(parts), rule="§4")
        codes = []
        for fname, fexpr, fline, fcol in e.fields:
            t, c = self.expr(fexpr)
            t = self.expect_type(t, want[fname], fexpr, f"field `{fname}`")
            self.consume(fexpr, t)
            codes.append(f"{fname}: ({c})")
        return USER(e.name), f"{e.name} {{ " + ", ".join(codes) + " }"

