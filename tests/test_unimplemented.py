"""No exported `unimplemented!()` stub is left in ffi/src, and the GUIDE's
"Unimplemented functions" section names none — no silent discrepancy.

The scan covers all of ffi/src: not every stub lived in the former
unimplemented.rs (historically 5 lived elsewhere, unnoticed by the
GUIDE). A stub = an exported function whose body calls `unimplemented!()`
up to the next exported function in the file. Should one come back, it
must be documented in the GUIDE, and the GUIDE must name no other.
"""
import os
import re
import unittest

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))

FN_DECL = re.compile(r'pub (?:unsafe )?extern "C" fn (wgpu\w+)\s*\(')


def unimplemented_functions() -> set[str]:
    src_dir = os.path.join(ROOT, "ffi", "src")
    stubs: set[str] = set()
    for root, _dirs, files in os.walk(src_dir):
        for name in sorted(files):
            if not name.endswith(".rs"):
                continue
            src = open(os.path.join(root, name)).read()
            decls = list(FN_DECL.finditer(src))
            for i, m in enumerate(decls):
                body_end = decls[i + 1].start() if i + 1 < len(decls) else len(src)
                if "unimplemented!" in src[m.start() : body_end]:
                    stubs.add(m.group(1))
    return stubs


def guide_documented() -> set[str]:
    guide = open(os.path.join(ROOT, "packaging/GUIDE.md")).read()
    m = re.search(r"## [^\n]*[Uu]nimplemented functions[^\n]*\n(.*?)(?=\n## |\Z)", guide, re.S)  # matches the GUIDE heading
    if not m:
        return set()
    return set(re.findall(r"\b(wgpu\w+)\b", m.group(1)))


class Unimplemented(unittest.TestCase):
    def test_no_stub_is_left(self):
        """Every function declared in the headers is implemented."""
        stubs = unimplemented_functions()
        self.assertEqual(stubs, set(), f"`unimplemented!()` stubs in ffi/src: {sorted(stubs)}")

    def test_stubs_and_guide_agree(self):
        """Should a stub come back, it is documented in the GUIDE, and the
        GUIDE names no implemented function as a stub."""
        stubs = unimplemented_functions()
        missing = sorted(stubs - guide_documented())
        self.assertEqual(missing, [], f"stubs not documented in the GUIDE: {missing}")
        self.assertEqual(sorted(guide_documented() - unimplemented_functions()), [])


unittest.main()
