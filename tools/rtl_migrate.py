#!/usr/bin/env python3
"""Migration of the texts of the interface to their visual order (B.5 of the
étape 3 lot 3, D-132): every place where a text enters egui goes through
`rtl::t` (one line per paragraph), `rtl::v` (a label that wraps at the width
the `ui` has left) or `rtl::tip` (a tooltip).

    python3 tools/rtl_migrate.py [--check] src/ui/*.rs

The tool reads the Rust source roughly (strings, characters, comments and
nesting are understood, types are not): it wraps the text argument of the
widgets and of the calls listed below, leaves alone a literal, a text
already converted and a `RichText` / `Label` built in place (converted
where it is built), and adds `use crate::ui::rtl;` to the file. `--check`
lists what it would change and exits with 1 when there is something (the
test `tests/rtl_entries.rs` keeps the state). The result is compiled and
read again by hand: a type the trait `rtl::Visual` does not know shows as a
compile error.
"""
import re
import sys

# Methods: name -> (index of the text argument, kind). Kinds: "wrap" (a
# label, converted at the width the receiver `ui` has left), "line" (one
# line), "tip" (a tooltip).
METHODS = {
    "label": (0, "wrap"), "heading": (0, "wrap"), "strong": (0, "wrap"),
    "weak": (0, "wrap"), "small": (0, "wrap"), "monospace": (0, "line"),
    "colored_label": (1, "wrap"),
    "button": (0, "line"), "small_button": (0, "line"),
    "checkbox": (1, "line"), "radio_value": (2, "line"), "radio": (1, "line"),
    "selectable_value": (2, "line"), "selectable_label": (1, "line"),
    "toggle_value": (1, "line"), "menu_button": (0, "line"),
    "collapsing": (0, "line"),
    "on_hover_text": (0, "tip"), "on_disabled_hover_text": (0, "tip"),
    "on_hover_text_at_pointer": (0, "tip"),
    "hint_text": (0, "line"), "selected_text": (0, "line"),
    "shortcut_text": (0, "line"),
}
# Constructors: name -> (index, kind). « inner »: converted at the width of
# the label that receives it when there is one, on one line otherwise.
CTORS = {
    "Button::new": (0, "line"), "Button::selectable": (1, "line"),
    "Checkbox::new": (1, "line"), "Window::new": (0, "line"),
    "CollapsingHeader::new": (0, "line"), "SelectableLabel::new": (1, "line"),
    "RadioButton::new": (1, "line"),
    "RichText::new": (0, "inner"), "Label::new": (0, "inner"),
}
# The calls a constructor converted « inner » looks for around it.
LABELS = {"label", "colored_label", "heading", "strong", "weak", "small",
          "add", "add_sized", "add_enabled", "put"}

SKIP_PREFIX = ('"', "r\"", "r#\"", "rtl::", "crate::ui::rtl::", "egui::RichText::new(",
               "RichText::new(", "egui::Label::new(", "Label::new(", "egui::Button::new(",
               "Button::new(", "crate::ui::bidi::", "bidi::", "super::bidi::", "egui::Image",
               "egui::include_image", "crate::icons::", "icons::", "egui::WidgetText::",
               "egui::Atom", "label_job", "job", "galley", "egui::text::LayoutJob")


def code_mask(src):
    """For each byte: True when it is code (not in a string, char or comment)."""
    n = len(src)
    mask = [True] * n
    i = 0
    while i < n:
        c = src[i]
        if src.startswith("//", i):
            j = src.find("\n", i)
            j = n if j < 0 else j
            for k in range(i, j):
                mask[k] = False
            i = j
            continue
        if src.startswith("/*", i):
            j = src.find("*/", i + 2)
            j = n if j < 0 else j + 2
            for k in range(i, j):
                mask[k] = False
            i = j
            continue
        m = re.match(r'(b?r)(#*)"', src[i:i + 40])
        if m and (i == 0 or not (src[i - 1].isalnum() or src[i - 1] == "_")):
            close = '"' + m.group(2)
            j = src.find(close, i + len(m.group(0)))
            j = n if j < 0 else j + len(close)
            for k in range(i, j):
                mask[k] = False
            i = j
            continue
        if c == '"':
            j = i + 1
            while j < n and src[j] != '"':
                j += 2 if src[j] == "\\" else 1
            j += 1
            for k in range(i, min(j, n)):
                mask[k] = False
            i = j
            continue
        if c == "'":
            # A character literal, not a lifetime.
            m = re.match(r"'(\\.[^']*|[^'\\])'", src[i:i + 12])
            if m:
                for k in range(i, i + len(m.group(0))):
                    mask[k] = False
                i += len(m.group(0))
                continue
        i += 1
    return mask


def args_of(src, mask, open_paren):
    """The spans of the arguments of the call whose `(` is at `open_paren`,
    and the position of its `)`."""
    depth = 0
    spans = []
    start = open_paren + 1
    i = open_paren
    n = len(src)
    while i < n:
        if mask[i]:
            c = src[i]
            if c in "([{":
                depth += 1
            elif c in ")]}":
                depth -= 1
                if depth == 0:
                    spans.append((start, i))
                    return spans, i
            elif c == "," and depth == 1:
                spans.append((start, i))
                start = i + 1
        i += 1
    return None, None


RECV = re.compile(r"([A-Za-z_][A-Za-z0-9_]*)\s*$")


def receiver(src, dot):
    """The receiver of a method call whose `.` is at `dot`: a plain
    identifier, or None."""
    m = RECV.search(src[max(0, dot - 60):dot])
    if not m:
        return None
    name = m.group(1)
    # Only an `ui` is an egui `Ui` for sure (`stack.label(…)` is not).
    if not (name == "ui" or name.startswith("ui_") or name.endswith("_ui")):
        return "?" + name
    before = src[max(0, dot - 60):dot][: m.start()].rstrip()
    if before.endswith(".") or before.endswith("::") or name in ("self", "Some"):
        return None
    return name


def calls(src, mask):
    """Every call of the lists: (kind, name, open paren, receiver)."""
    out = []
    for m in re.finditer(r"\.\s*([a-z_]+)\s*\(", src):
        if not mask[m.start()]:
            continue
        name = m.group(1)
        if name in METHODS or name in LABELS or name == "text":
            open_p = m.end() - 1
            out.append(("method", name, open_p, receiver(src, m.start()), m.start()))
    for m in re.finditer(r"(?:egui::)?([A-Z][A-Za-z]*::(?:new|selectable))\s*\(", src):
        if not mask[m.start()]:
            continue
        name = m.group(1)
        if name in CTORS:
            out.append(("ctor", name, m.end() - 1, None, m.start()))
    return out


def plan(src):
    mask = code_mask(src)
    found = calls(src, mask)
    spans = []
    for kind, name, open_p, recv, at in found:
        a, close = args_of(src, mask, open_p)
        if a is None:
            continue
        spans.append((kind, name, open_p, close, recv, a, at))
    edits = []
    for kind, name, open_p, close, recv, a, at in spans:
        if kind == "method":
            if name == "text":
                # `painter.text(pos, align, text, font, color)`.
                head = src[max(0, at - 20):at]
                if not (head.endswith("painter()") or head.rstrip().endswith("painter")):
                    continue
                idx, how = 2, "line"
            elif name in METHODS:
                idx, how = METHODS[name]
                # `stack.label(&i18n)`: not a widget.
                if recv and recv.startswith("?") and how == "wrap":
                    continue
                if recv and recv.startswith("?"):
                    recv = None
            else:
                continue
        else:
            idx, how = CTORS[name]
        if idx >= len(a):
            continue
        s, e = a[idx]
        text = src[s:e]
        body = text.strip()
        if not body or body.startswith(SKIP_PREFIX) or body.startswith("|"):
            continue
        if how == "wrap":
            how = ("wrap", recv) if recv else "line"
        if how == "inner":
            how = "line"
            # The nearest call around it: a label that wraps, or a widget.
            around = [x for x in spans if x[2] < open_p and x[3] > close]
            around.sort(key=lambda x: x[2], reverse=True)
            for k2, n2, _o, _c, r2, _a, _at in around:
                if k2 == "ctor" and n2 == "Label::new":
                    continue
                if k2 == "method" and n2 in LABELS:
                    if r2 and not r2.startswith("?"):
                        how = ("wrap", r2)
                    break
                break
        lead = len(text) - len(text.lstrip())
        trail = len(text) - len(text.rstrip())
        s2, e2 = s + lead, e - trail
        if how == "tip":
            new = f"rtl::tip({src[s2:e2]})"
        elif how == "line":
            new = f"rtl::t({src[s2:e2]})"
        else:
            new = f"rtl::v({how[1]}, {src[s2:e2]})"
        edits.append((s2, e2, new))
    return sorted(edits)


def apply_all(src, edits):
    # Edits sorted by start descending; an outer edit (earlier start, later
    # end) is applied after the inner ones, its end shifted by them.
    pending = sorted(edits, key=lambda x: (x[0], -x[1]))
    out = src
    while pending:
        s, e, new = pending.pop()
        prefix = new[: new.index(",") + 2] if new.startswith("rtl::v(") else new[: new.index("(") + 1]
        out = out[:s] + prefix + out[s:e] + ")" + out[e:]
        shift = len(prefix) + 1
        pending = [(s2, e2 + shift if e2 >= e else e2, n2) for s2, e2, n2 in pending]
    return out


def add_use(src):
    if re.search(r"^use crate::ui::rtl;", src, re.M):
        return src
    m = re.search(r"^use ", src, re.M)
    if not m:
        m = re.search(r"^(?!//)(?!#!?\[).+", src, re.M)
    return src[: m.start()] + "use crate::ui::rtl;\n" + src[m.start():]


def main():
    check = "--check" in sys.argv
    files = [f for f in sys.argv[1:] if not f.startswith("--")]
    total = 0
    for f in files:
        # The two modules that lay the texts out themselves (any separator:
        # the test gives Windows paths there).
        if re.split(r"[\\/]", f)[-1] in ("bidi.rs", "rtl.rs"):
            continue
        src = open(f, encoding="utf-8").read()
        edits = plan(src)
        if not edits:
            continue
        total += len(edits)
        if check:
            for s, _e, new in edits:
                line = src.count("\n", 0, s) + 1
                print(f"{f}:{line}: {new[:90]}")
            continue
        out = add_use(apply_all(src, edits))
        open(f, "w", encoding="utf-8").write(out)
        print(f"{f}: {len(edits)}")
    print(f"total: {total}")
    sys.exit(1 if check and total else 0)


if __name__ == "__main__":
    main()
