#!/usr/bin/env python3
"""Generate the IFC-SPF wire catalog from a pinned, independently reflected IFC release.

Requires local official IFC4X3_ADD2.exp and IfcOpenShell 0.9.0.post1. No network
access. The output contains declaration/slot metadata, not EXPRESS rules or prose.
"""

import argparse
from dataclasses import dataclass
import hashlib
import json
from pathlib import Path
import re
import sys

SCHEMA = "IFC4X3_ADD2"
SOURCE_SHA256 = "f67c8762b13a099c28082061e6f16b9ef1284ceec34069792afc702725675860"
REFLECTION_VERSION = "0.9.0.post1"
DEFAULT_OUTPUT = Path(__file__).resolve().parents[1] / "schema" / "ifc4x3-add2-wire.json"
SCALARS = frozenset({"BINARY", "BOOLEAN", "INTEGER", "LOGICAL", "NUMBER", "REAL", "STRING"})
AGGREGATES = frozenset({"ARRAY", "BAG", "LIST", "SET"})
WORD = r"[A-Za-z][A-Za-z0-9_]*"
IDENTIFIER = re.compile(WORD)
TYPE_TOKEN = re.compile(rf"\s*({WORD}|-?[0-9]+|[\[\]:()?])")


class CatalogError(ValueError):
    """The pinned EXPRESS release or reflection disagrees with the catalog."""


def verify(actual, expected, path):
    if actual != expected:
        raise CatalogError(f"{path}: EXPRESS={expected!r}; reflection={actual!r}")


def remove_comments(source):
    # Quoted values can contain a comment token. Preserve them while stripping
    # both forms of EXPRESS comments, retaining newlines for anchored parsing.
    token = re.compile(r"'(?:''|[^'])*'|\"(?:\"\"|[^\"])*\"|--[^\r\n]*|\(\*.*?\*\)", re.S)

    def replace(match):
        value = match.group()
        return value if value.startswith(("'", '"')) else "\n" * value.count("\n")

    return token.sub(replace, source)


class TypeParser:
    """Parse only the EXPRESS declarations that occupy wire slots in this release."""

    def __init__(self, source):
        comment_free = source.strip()
        self.tokens = []
        while comment_free:
            token = TYPE_TOKEN.match(comment_free)
            if token is None:
                raise CatalogError(f"unrecognized EXPRESS wire type at {comment_free!r}")
            self.tokens.append(token[1])
            comment_free = comment_free[token.end():]
        self.index = 0

    def next(self):
        if self.index == len(self.tokens):
            raise CatalogError("unexpected end of EXPRESS wire type")
        value = self.tokens[self.index]
        self.index += 1
        return value

    def at(self, token):
        if self.index != len(self.tokens) and self.tokens[self.index] == token:
            self.index += 1
            return True
        return False

    def expect(self, token):
        found = self.next()
        if found != token:
            raise CatalogError(f"expected {token!r} in EXPRESS wire type, found {found!r}")

    def integer(self):
        token = self.next()
        try:
            return int(token)
        except ValueError as exc:
            raise CatalogError(f"nonliteral bound {token!r} in EXPRESS wire type") from exc

    def expr(self):
        name = self.next()
        if name in AGGREGATES:
            self.expect("[")
            lower = self.integer()
            self.expect(":")
            upper = None if self.at("?") else self.integer()
            self.expect("]")
            self.expect("OF")
            element_optional = self.at("OPTIONAL")
            explicit_unique = self.at("UNIQUE")
            return {"aggregate": {
                "kind": name,
                "lower": lower,
                "upper": upper,
                "unique": name == "SET" or explicit_unique,
                "element_optional": element_optional,
                "element": self.expr(),
            }}
        if name in SCALARS:
            out = {"scalar": name}
            if name in {"BINARY", "REAL", "STRING"} and self.at("("):
                out["width"] = self.integer()
                self.expect(")")
                if name != "REAL" and self.at("FIXED"):
                    out["fixed"] = True
            return out
        if not IDENTIFIER.fullmatch(name):
            raise CatalogError(f"expected EXPRESS type name, found {name!r}")
        return {"named": name}


def source_type(source):
    parser = TypeParser(source)
    result = parser.expr()
    if parser.index != len(parser.tokens):
        raise CatalogError(f"trailing tokens in EXPRESS wire type {source!r}")
    return result


@dataclass
class SourceEntity:
    parent: str | None
    abstract: bool
    fields: list
    redeclared: dict


def source_entity(header, body):
    parent = re.search(rf"\bSUBTYPE\s+OF\s*\(\s*({WORD})\s*\)", header)
    is_abstract = re.search(r"\bABSTRACT\b", header) is not None
    explicit, *sections = re.split(r"(?m)^[ \t]*(DERIVE|INVERSE|UNIQUE|WHERE)[ \t]*$", body)
    fields = []
    for declaration in explicit.split(";"):
        declaration = declaration.strip()
        if not declaration:
            continue
        slot = re.fullmatch(rf"({WORD})\s*:\s*(?:(OPTIONAL)\s+)?(.+)", declaration, re.S)
        if slot is None:
            raise CatalogError(f"invalid EXPRESS explicit field {declaration!r}")
        fields.append({
            "name": slot[1],
            "optional": slot[2] is not None,
            "derived": False,
            "type": source_type(slot[3]),
        })

    redeclared = {}
    for kind, source in zip(sections[::2], sections[1::2]):
        if kind != "DERIVE":
            continue
        for match in re.finditer(rf"SELF\\({WORD})\.({WORD})\s*:\s*(.+?)\s*:=", source, re.S):
            owner, name, declared = match.groups()
            if name in redeclared:
                raise CatalogError(f"repeated inherited DERIVE declaration for {name}")
            redeclared[name] = (owner, source_type(declared))
    return SourceEntity(parent[1] if parent else None, is_abstract, fields, redeclared)


def parse_source(source):
    source = remove_comments(source)
    names = re.findall(rf"(?m)^SCHEMA\s+({WORD})\s*;", source)
    if names != [SCHEMA]:
        raise CatalogError(f"expected exactly schema {SCHEMA}; found {names}")

    entities = {}
    for name, header, body in re.findall(
        rf"(?ms)^ENTITY\s+({WORD})\b([^;]*);(.*?)^END_ENTITY\s*;", source
    ):
        if name in entities:
            raise CatalogError(f"duplicated EXPRESS entity {name}")
        try:
            entities[name] = source_entity(header, body)
        except CatalogError as exc:
            raise CatalogError(f"{name}: {exc}") from exc

    types = {}
    for name, body in re.findall(
        rf"(?ms)^TYPE\s+({WORD})\s*=\s*([^;]+);.*?^END_TYPE\s*;", source
    ):
        if name in types:
            raise CatalogError(f"duplicated EXPRESS TYPE {name}")
        union = re.fullmatch(r"(ENUMERATION\s+OF|SELECT)\s*\(\s*(.*?)\s*\)\s*", body, re.S)
        try:
            if union:
                options = [member.strip() for member in union[2].split(",")]
                if not all(IDENTIFIER.fullmatch(member) for member in options):
                    raise CatalogError(f"invalid TYPE options {options}")
                types[name] = {"select" if union[1] == "SELECT" else "enum": options}
            else:
                types[name] = {"alias": source_type(body)}
        except CatalogError as exc:
            raise CatalogError(f"{name}: {exc}") from exc

    verify(sorted(entities), sorted(re.findall(rf"(?m)^ENTITY\s+({WORD})\b", source)),
           "EXPRESS entity parser inventory")
    verify(sorted(types), sorted(re.findall(rf"(?m)^TYPE\s+({WORD})\b", source)),
           "EXPRESS TYPE parser inventory")
    return entities, types


def flatten(source_entities, name, cached):
    if name in cached:
        return cached[name]
    entity = source_entities[name]
    fields = []
    ancestors = set()
    if entity.parent is not None:
        fields = [dict(field) for field in flatten(source_entities, entity.parent, cached)]
        ancestor = entity.parent
        while ancestor is not None:
            ancestors.add(ancestor)
            ancestor = source_entities[ancestor].parent
    by_name = {field["name"]: field for field in fields}
    for key, (owner, declared_type) in entity.redeclared.items():
        if owner not in ancestors or key not in by_name:
            raise CatalogError(f"{name}.{key}: DERIVE does not match an inherited explicit slot")
        verify(declared_type, by_name[key]["type"], f"{name}.{key} DERIVE type")
        by_name[key]["derived"] = True
    for field in entity.fields:
        if field["name"] in by_name:
            raise CatalogError(f"{name}.{field['name']}: unexpected shadowed explicit field")
        fields.append(dict(field))
    cached[name] = fields
    return fields


def reflection_type(reflected, source, wrapper, path):
    """Take reflection shape and supplement flags that its wrapper drops."""
    if isinstance(reflected, wrapper.named_type):
        actual = {"named": reflected.declared_type().name()}
        verify(actual, source, path)
        return actual
    if isinstance(reflected, wrapper.simple_type):
        actual = {"scalar": reflected.declared_type().upper()}
        verify(actual, {key: value for key, value in source.items() if key not in ("width", "fixed")}, path)
        actual.update({key: value for key, value in source.items() if key in ("width", "fixed")})
        return actual
    if isinstance(reflected, wrapper.aggregation_type):
        if "aggregate" not in source:
            raise CatalogError(f"{path}: reflection exposes an aggregate; EXPRESS={source!r}")
        spec = source["aggregate"]
        actual = {
            "kind": reflected.type_of_aggregation_string().upper(),
            "lower": reflected.bound1(),
            "upper": None if reflected.bound2() == -1 else reflected.bound2(),
        }
        verify(actual, {k: spec[k] for k in ("kind", "lower", "upper")}, path)
        return {"aggregate": {
            **actual,
            "unique": spec["unique"],
            "element_optional": spec["element_optional"],
            "element": reflection_type(reflected.type_of_element(), spec["element"], wrapper, path + " element"),
        }}
    raise CatalogError(f"{path}: unknown reflection type {type(reflected).__name__}")


def reflection_catalog(express_bytes, wrapper):
    source_entities, source_types = parse_source(express_bytes.decode("utf-8"))
    schema = wrapper.schema_by_name(SCHEMA)
    verify(schema.name(), SCHEMA, "schema name")
    entities = {}
    types = {}
    cached = {}
    reflection_names = {d.name() for d in schema.declarations()}
    source_names = set(source_entities) | set(source_types)
    if reflection_names != source_names:
        raise CatalogError(
            f"release inventory mismatch: EXPRESS only {sorted(source_names - reflection_names)}; "
            f"reflection only {sorted(reflection_names - source_names)}"
        )

    for declaration in sorted(schema.declarations(), key=lambda item: item.name()):
        name = declaration.name()
        if isinstance(declaration, wrapper.entity):
            expected = source_entities[name]
            parent = declaration.supertype()
            supertype = parent.name() if parent is not None else None
            verify(supertype, expected.parent, f"{name} supertype")
            verify(declaration.is_abstract(), expected.abstract, f"{name} abstract flag")
            source_fields = flatten(source_entities, name, cached)
            declared = list(declaration.all_attributes())
            flags = list(declaration.derived())
            verify(len(declared), len(source_fields), f"{name} wire slot count")
            verify(len(flags), len(source_fields), f"{name} DERIVE slot count")
            verify(
                [a.name() for a in declaration.attributes()],
                [a["name"] for a in expected.fields],
                f"{name} locally declared fields",
            )
            fields = []
            for slot, derived, field in zip(declared, flags, source_fields):
                path = f"{name}.{field['name']}"
                verify(slot.name(), field["name"], f"{path} slot name")
                verify(slot.optional(), field["optional"], f"{path} optional flag")
                verify(derived, field["derived"], f"{path} DERIVE flag")
                fields.append({
                    "name": slot.name(), "optional": slot.optional(), "derived": derived,
                    "type": reflection_type(slot.type_of_attribute(), field["type"], wrapper, path),
                })
            entities[name] = {"supertype": supertype, "abstract": declaration.is_abstract(), "fields": fields}
        else:
            expected = source_types[name]
            if isinstance(declaration, wrapper.type_declaration):
                if "alias" not in expected:
                    raise CatalogError(f"{name}: reflection exposes an alias; EXPRESS={expected!r}")
                actual = {"alias": reflection_type(declaration.declared_type(), expected["alias"], wrapper, name)}
            elif isinstance(declaration, wrapper.enumeration_type):
                actual = {"enum": list(declaration.enumeration_items())}
            elif isinstance(declaration, wrapper.select_type):
                actual = {"select": [option.name() for option in declaration.select_list()]}
            else:
                raise CatalogError(f"{name}: unknown reflection declaration {type(declaration).__name__}")
            verify(actual, expected, f"{name} declaration")
            types[name] = actual
    verify(sorted(entities), sorted(source_entities), "entity inventory")
    verify(sorted(types), sorted(source_types), "defined TYPE inventory")
    return {
        "schema": SCHEMA,
        "source_sha256": hashlib.sha256(express_bytes).hexdigest(),
        "entities": entities,
        "types": types,
    }


def generate(express):
    release = express.read_bytes()
    actual_sha = hashlib.sha256(release).hexdigest()
    if actual_sha != SOURCE_SHA256:
        raise CatalogError(f"expected the official EXPRESS SHA-256 {SOURCE_SHA256}; got {actual_sha}")
    try:
        import ifcopenshell
        from ifcopenshell import ifcopenshell_wrapper
    except ImportError as exc:
        raise CatalogError(f"use a local Python environment with IfcOpenShell {REFLECTION_VERSION}") from exc
    if ifcopenshell.version != REFLECTION_VERSION:
        raise CatalogError(f"IfcOpenShell {REFLECTION_VERSION} required; found {ifcopenshell.version}")
    return reflection_catalog(release, ifcopenshell_wrapper)


def render(catalog):
    """One stable, compact line per declaration so schema diffs remain reviewable."""
    def json_value(value):
        return json.dumps(value, separators=(",", ":"), ensure_ascii=True, allow_nan=False)

    def declarations(group):
        return ",\n".join(f"    {json_value(key)}: {json_value(value)}" for key, value in group.items())

    return (
        "{\n"
        f'  "schema": {json_value(catalog["schema"])},\n'
        f'  "source_sha256": {json_value(catalog["source_sha256"])},\n'
        '  "entities": {\n' + declarations(catalog["entities"]) + "\n  },\n"
        '  "types": {\n' + declarations(catalog["types"]) + "\n  }\n}\n"
    ).encode("ascii")


def main(argv=None):
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("--express", type=Path, required=True, help="published IFC4X3_ADD2.exp")
    cli.add_argument("--out", type=Path, default=DEFAULT_OUTPUT, help="generated catalog path")
    cli.add_argument("--check", action="store_true", help="compare only; never modify the catalog")
    args = cli.parse_args(argv)
    try:
        catalog = generate(args.express)
        expected = render(catalog)
        if args.check:
            if args.out.read_bytes() != expected:
                raise CatalogError(f"{args.out} is not the reproducible catalog")
        else:
            args.out.write_bytes(expected)
    except (OSError, CatalogError) as exc:
        print(f"ERROR: {exc}", file=sys.stderr)
        return 1
    print(
        f"{SCHEMA}: {len(catalog['entities'])} entities, {len(catalog['types'])} defined types, "
        f"{len(expected)} bytes, SHA-256 {hashlib.sha256(expected).hexdigest()}"
    )
    return 0


if __name__ == "__main__":
    sys.exit(main())
