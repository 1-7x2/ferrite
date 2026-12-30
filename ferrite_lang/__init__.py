"""Ferrite v0.1 — an LLM-friendly language that compiles to safe Rust."""
from .lexer import lex
from .parser import Parser
from .checker import Checker
from .diagnostics import VERSION

def compile_source(src, path):
    toks = lex(src, path)
    items = Parser(toks).program()
    return Checker(items).run()

