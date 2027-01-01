"""The Rust boundaries described in engineering/architecture.md.

Reads manifests and source as text, so it needs no build and also sees code for
other platforms and features. app/src/boundaries.test.ts covers the frontend.
"""

from __future__ import annotations

import re
import tomllib
from collections.abc import Iterator
from graphlib import CycleError, TopologicalSorter
from itertools import pairwise
from pathlib import Path
from typing import Any

ROOT = Path(__file__).parents[2]
GUIDE = "engineering/architecture.md"
CORE = ROOT / "crates/core/src"
APP = ROOT / "app/src-tauri/src"

RustPath = tuple[str, ...]


# --- Crates ---


def allowed_crates() -> dict[str, set[str]]:
    """The guide's crate table: each crate and what it may depend on."""
    rows = re.findall(
        r"^\| `(parallax-[\w-]+)` \|.*\|([^|]*)\|$",
        (ROOT / GUIDE).read_text(encoding="utf-8"),
        re.MULTILINE,
    )
    names = [crate for crate, _ in rows]
    repeated = {crate for crate in names if names.count(crate) > 1}
    assert not repeated, f"The crate table in {GUIDE} lists {repeated} more than once."
    return {crate: set(re.findall(r"`([\w-]+)`", allowed)) for crate, allowed in rows}


def manifests() -> dict[str, dict[str, Any]]:
    paths = [*ROOT.glob("crates/*/Cargo.toml"), APP.parent / "Cargo.toml"]
    found = [tomllib.loads(path.read_text(encoding="utf-8")) for path in paths]
    return {manifest["package"]["name"]: manifest for manifest in found}


def normal_dependencies(manifest: dict[str, Any]) -> Iterator[tuple[str, Any]]:
    """What a build of the crate uses on any platform, so not dev-dependencies.
    Each has its real name and what the workspace's entry for it adds."""
    workspace = tomllib.loads((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
    shared = workspace["workspace"]["dependencies"]
    for table in (manifest, *manifest.get("target", {}).values()):
        for kind in ("dependencies", "build-dependencies"):
            for key, spec in table.get(kind, {}).items():
                details = spec if isinstance(spec, dict) else {}
                entry = shared[key] if details.get("workspace") else {}
                inherited = entry if isinstance(entry, dict) else {}
                features = [
                    *inherited.get("features", []),
                    *details.get("features", []),
                ]
                details = {**inherited, **details, "features": features}
                yield details.get("package", key), details


def test_crates_depend_only_on_what_the_guide_allows() -> None:
    allowed = allowed_crates()
    crates = manifests()
    assert allowed.keys() == crates.keys(), (
        f"The crate table in {GUIDE} must list every workspace crate. "
        "Add a new crate there with its purpose and what it may depend on."
    )
    unknown = set().union(*allowed.values()) - crates.keys()
    assert not unknown, (
        f"The crate table in {GUIDE} allows {unknown}, which the workspace doesn't "
        "have. Correct or remove the name."
    )
    wrong = [
        f"{crate} depends on {name}"
        for crate, manifest in crates.items()
        for name, _ in normal_dependencies(manifest)
        if name in crates and name not in allowed[crate]
    ]
    assert not wrong, (
        f"{wrong} isn't allowed by the crate table in {GUIDE}. Move the code to a "
        "crate that may use both, usually parallax-core, or change the table if "
        "the layers should change."
    )


def test_specta_is_only_used_to_write_the_bindings() -> None:
    wrong = []
    for crate, manifest in manifests().items():
        for name, details in normal_dependencies(manifest):
            if "specta" in name and not details.get("optional"):
                wrong.append(f"{crate} always depends on {name}")
            if name.startswith(("parallax-", "tauri")) and any(
                feature == "bindings" or "specta" in feature
                for feature in details["features"]
            ):
                wrong.append(f"{crate} turns on the bindings of {name}")
        for feature, enables in manifest.get("features", {}).items():
            if feature != "bindings" and any(
                "specta" in item or item.endswith("bindings") for item in enables
            ):
                wrong.append(f"{crate}'s feature {feature} turns on bindings")
    assert not wrong, (
        f"{wrong}. Specta describes types for app/src/api/bindings.ts in tests and "
        "mustn't be in a normal build: make it optional behind the crate's "
        "`bindings` feature, which only the app's dev-dependencies turn on."
    )


# --- Modules ---

# Comments, then strings and characters, which can hold anything.
NOT_CODE = re.compile(
    r"""//[^\n]*|/\*.*?\*/
    |(?P<text>\bb?r(?P<hashes>\#*)".*?"(?P=hashes)
    |b?"(?:\\.|[^"\\])*"
    |b?'(?:\\(?:u\{[^}]*\}|x..|.)|[^\\'])')""",
    re.DOTALL | re.VERBOSE,
)


# `#[cfg(test)]`, or `#[cfg(all(test, ...))]`.
TEST_ONLY = re.compile(r"#\[cfg\((?:test\)|all\(test\b)[^\]]*\]")
# What starts an item, after its other attributes. Anything else is a field, a
# variant or an arm, which a comma ends.
ITEM = re.compile(
    r"(?:\s*#\[[^\]]*\])*\s*(?:pub\b\s*(?:\([^)]*\))?\s*)?"
    r"(?:async|const|enum|extern|fn|impl|macro_rules|mod|static|struct|trait|type"
    r"|union|unsafe|use)\b"
)


def production_code(source: str) -> str:
    """Rust without comments, the contents of strings, or test-only items."""
    code = NOT_CODE.sub(lambda match: '""' if match["text"] else " ", source)
    while test := TEST_ONLY.search(code):
        is_item = ITEM.match(code, test.end())
        depth, generics, end = 0, 0, len(code)
        for at in range(test.end(), len(code)):
            char = code[at]
            depth += {"{": 1, "(": 1, "[": 1, "}": -1, ")": -1, "]": -1}.get(char, 0)
            if char == "<" or (char == ">" and code[at - 1] not in "-="):
                generics += 1 if char == "<" else -1
            # The last field or variant ends where what holds it does.
            if depth < 0:
                end = at
                break
            # An item ends with its braces or a semicolon; an attribute doesn't.
            if depth == 0 and (
                char in ";}" or (char == "," and not is_item and generics == 0)
            ):
                end = at + 1
                break
        code = code[: test.start()] + code[end:]
    return code


def expand_use(tree: str, prefix: RustPath = ()) -> Iterator[RustPath]:
    """Each path that `use tree;` names."""
    head, braces, rest = tree.partition("{")
    names = (name.split(" as ")[0].strip() for name in head.split("::"))
    path = (*prefix, *(name for name in names if name))
    if not braces:
        yield path[:-1] if len(path) > 1 and path[-1] == "self" else path
        return
    depth, item = 0, ""
    for char in rest.rpartition("}")[0] + ",":
        depth += {"{": 1, "}": -1}.get(char, 0)
        if char == "," and depth == 0:
            if item.strip():
                yield from expand_use(item, path)
            item = ""
        else:
            item += char


def rust_paths(source: str, module: RustPath) -> set[RustPath]:
    """Every path production code in `module` names, with `self` and `super`
    written out from `crate`."""
    use = re.compile(r"\buse\s+([^;]+);")
    code = production_code(source)
    found = [path for tree in use.findall(code) for path in expand_use(tree)]
    inline = re.findall(r"\b\w+(?:\s*::\s*\w+)+", use.sub("", code))
    found += [tuple(re.split(r"\s*::\s*", path)) for path in inline]
    resolved = set()
    for path in found:
        if path[0] in ("self", "super"):
            here = list(module)
            while path and path[0] in ("self", "super"):
                if path[0] == "super":
                    here = here[:-1]
                path = path[1:]
            path = ("crate", *here, *path)
        resolved.add(path)
    return resolved


def modules(src: Path) -> dict[str, set[RustPath]]:
    """The paths each top-level module of a crate names, submodules included.
    Modules declared only for tests are left out."""
    root = production_code((src / "lib.rs").read_text(encoding="utf-8"))
    found: dict[str, set[RustPath]] = {}
    for name in re.findall(r"\bmod (\w+);", root):
        found[name] = set()
        for file in (src / f"{name}.rs", *(src / name).rglob("*.rs")):
            module = file.relative_to(src).with_suffix("").parts
            found[name] |= rust_paths(file.read_text(encoding="utf-8"), module)
    return found


def imports(src: Path) -> dict[str, set[str]]:
    """The other top-level modules each one uses."""
    found = modules(src)
    return {
        name: {path[1] for path in paths if path[0] == "crate" and len(path) > 1}
        & (found.keys() - {name})
        for name, paths in found.items()
    }


def assert_no_cycle(graph: dict[str, set[str]]) -> None:
    try:
        TopologicalSorter(graph).prepare()
    except CycleError as error:
        cycle = " -> ".join(reversed(error.args[1]))
        raise AssertionError(
            f"These modules import each other: {cycle}. Move what they share into "
            "a module below them."
        ) from None


def assert_nothing_uses_lib(src: Path) -> None:
    found = modules(src)
    upward = [
        f"{name} uses {'::'.join(path)}"
        for name, paths in found.items()
        for path in paths
        if path[0] == "crate" and path[1:2] and path[1] not in found
    ]
    assert not upward, (
        f"{upward} in {src.relative_to(ROOT)}. lib.rs is above every module, so "
        "nothing imports from it: put the item in a module, and name what you use "
        "instead of `*`."
    )


def test_only_what_is_for_tests_is_left_out() -> None:
    source = """
        struct S {
            #[cfg(test)]
            calls: HashMap<crate::t::A, fn() -> crate::t::B>,
            kept: crate::kept::Field,
            #[cfg(test)]
            last: [crate::t::C; 2]
        }
        enum E { #[cfg(test)] #[allow(dead_code)] V(crate::t::D), K(crate::kept::Variant) }
        #[cfg(test)]
        pub(crate) fn two<A, B>(a: crate::t::E) -> crate::t::F { a }
        fn after() { crate::kept::after() }
    """
    assert {path for path in rust_paths(source, ()) if path[0] == "crate"} == {
        ("crate", "kept", "Field"),
        ("crate", "kept", "Variant"),
        ("crate", "kept", "after"),
    }


def test_paths_are_read_as_rust_reads_them() -> None:
    source = """
        //! [`crate::in_a_comment`] /* crate::in_a_comment::too */
        use crate::{error::{CmdResult, err}, kindle::{self, Kindles as K}, progress};
        use super::comics;
        #[cfg(test)]
        #[allow(dead_code)]
        use crate::only_for_tests;
        fn run<'a>(text: &'a str) -> super::super::transfer::SendError {
            let quote = ('"', "crate::in_a_string", r#"crate::in_a "raw" string"#);
            self::inner::call(crate::ingest::stage::<u8>(text))
        }
        #[cfg(all(test, not(target_os = "linux")))]
        mod tests { use crate::only_for_tests; fn t() { let brace = "}"; } }
        fn last() { crate::after_the_tests::call() }
    """
    local = {
        "::".join(path[1:])
        for path in rust_paths(source, ("kobo", "send"))
        if path[0] == "crate"
    }
    assert local == {
        "error::CmdResult",
        "error::err",
        "kindle",
        "kindle::Kindles",
        "progress",
        "kobo::comics",
        "transfer::SendError",
        "kobo::send::inner::call",
        "ingest::stage",
        "after_the_tests::call",
    }


def test_core_keeps_kobo_and_kindle_apart() -> None:
    graph = imports(CORE)
    wrong = [
        f"{name} imports {device}"
        for name, used in graph.items()
        for device in sorted(used & {"kobo", "kindle"})
    ]
    assert not wrong, (
        f"{wrong} in parallax-core. Kobo and Kindle workflows don't know each other, "
        "and modules for any device know neither. Move what's shared to a neutral "
        "module such as transfer or device_books, or the caller into the device's "
        f"module. See {GUIDE}."
    )
    for name, other in (("kobo", "kindle"), ("kindle", "kobo")):
        crate = f"parallax_device_{other}"
        assert not any(crate in path for path in modules(CORE)[name]), (
            f"parallax-core's {name} module uses {crate}. Only {other} and neutral "
            "modules may."
        )
    assert_no_cycle(graph)
    assert_nothing_uses_lib(CORE)


# Modules of the app that any feature may use. Every other one is a feature.
APP_SHARED = {
    "app_windows",
    "blocking",
    "connected",
    "error",
    "events",
    "kindle",
    "library_book",
    "preferences",
    "progress",
    "reader_events",
    "shared_library",
    "state",
    "theme",
    "upscale",
}
# Features that may use others.
APP_FEATURES = {
    "menu": {"about", "settings", "updates"},
    "reader": {"menu", "reader_loose_csp", "reader_place", "win_reader"},
    "library": {"reader"},
    "e2e": {"menu", "reader", "settings"},
}


def test_app_modules_depend_in_one_direction() -> None:
    graph = imports(APP)
    assert_no_cycle(graph)
    wrong = [
        f"{name} imports {other}"
        for name, used in graph.items()
        for other in sorted(used - APP_SHARED - APP_FEATURES.get(name, set()))
    ]
    assert not wrong, (
        f"{wrong} in app/src-tauri. A feature uses shared modules, not other "
        "features, and a shared module uses only shared ones. Move what both need "
        "into a shared module or parallax-core, and list a new shared module in "
        "APP_SHARED. If the module is only a part of one feature, put it in that "
        "feature's folder, or list it under the feature in APP_FEATURES. "
        f"See {GUIDE}."
    )
    assert_nothing_uses_lib(APP)


# A setting read or written by a name in the code. `production_code` has emptied
# the string, so any literal looks like this.
LITERAL_SETTING = re.compile(r"\.\s*(?:set_)?setting\(\s*\"\"")


def test_settings_are_named_by_their_keys() -> None:
    wrong = [
        str(file.relative_to(ROOT))
        for src in (CORE, ROOT / "crates/cli/src", APP)
        for file in sorted(src.rglob("*.rs"))
        if LITERAL_SETTING.search(production_code(file.read_text(encoding="utf-8")))
    ]
    assert not wrong, (
        f"{wrong} reads or saves a setting by a literal name, which skips its type. "
        "Use its key in parallax_core::settings: read it through the key, or pass "
        f"`.key` to save it. See {GUIDE}."
    )


# What finds or opens a device, as (owner, item).
DEVICE_OPENERS = {
    ("KoboDevice", "open"),
    ("KoboDevice", "detect"),
    ("KoboDevice", "detect_in_volumes"),
    ("KoboDevice", "detect_mounted"),
    ("KindleDevice", "new"),
    ("MtpStorage", "open"),
    ("MtpStorage", "open_at"),
    ("detect", "Connections"),
    ("detect", "drives"),
    ("detect", "drives_in_volumes"),
    ("detect", "open_drive"),
    ("detect", "mounted_drives"),
    ("kindle", "open"),
    ("kindle", "detect"),
    ("parallax_device_kindle", "Connections"),
}


def test_the_app_opens_devices_only_in_their_turn() -> None:
    paths = modules(APP)
    paths["lib"] = rust_paths((APP / "lib.rs").read_text(encoding="utf-8"), ())
    wrong = [
        f"{name}.rs uses {'::'.join(path)}"
        for name, used in paths.items()
        # kindle.rs is connected.rs's Kindle half: it calls these for it.
        if name not in ("connected", "kindle")
        for path in used
        if DEVICE_OPENERS & set(pairwise(path))
    ]
    assert not wrong, (
        f"{wrong}. Only connected.rs opens devices, so that two operations on one "
        "never overlap. Use Devices::with, with_kobo, with_any_kobo or list."
    )
