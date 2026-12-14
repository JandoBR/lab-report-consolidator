"""Transposes the ANLA geographic data dictionary into JSON schemas.

Usage: python3 -I scripts/gen_anla_schema.py DICCIONARIO.xlsx crates/anla/schema

Writes one `<Table>.json` per table listed in TABLES and a `domains.json` with
every domain those tables reference.
"""
import json
import sys
from pathlib import Path

import openpyxl

TABLES = [
    ("CAPAS GEOGRAFICAS", "PuntoMuestreoAguaSubter"),
    ("TABLAS", "MuestreoFisicoquimSubterTB"),
    ("TABLAS", "ParamFisicoquimSubterTB"),
]


def cell(value):
    if value is None:
        return ""
    return " ".join(str(value).split())


def read_block(rows, name):
    for i, row in enumerate(rows):
        labels = [cell(v) for v in row[:3]]
        if name in [cell(v) for v in row[1:4]] and any(
            l.startswith(("Feature Class", "Table")) for l in labels
        ):
            break
    else:
        raise SystemExit(f"block {name} not found")
    head = next(
        j for j in range(i, i + 12) if cell(rows[j][1]).upper() == "CAMPO"
    )
    fields = []
    for row in rows[head + 1 :]:
        field = cell(row[1])
        if not field or field.startswith("<<") or field.startswith("Feature"):
            break
        fields.append(
            {
                "name": field,
                "type": cell(row[2]),
                "size": int(row[3]) if isinstance(row[3], (int, float)) else None,
                "description": cell(row[4]),
                "domain": cell(row[5]) if cell(row[5]) != "N/A" else None,
                "obligation": cell(row[6]),
            }
        )
    return fields


def read_domains(rows, wanted):
    found = {}
    for i, row in enumerate(rows):
        if cell(row[1]) == "Dominio:" and cell(row[2]) in wanted:
            values = []
            for r in rows[i + 2 :]:
                if r[1] is None and r[2] is None:
                    break
                if cell(r[1]) == "Dominio:":
                    break
                values.append({"code": cell(r[1]), "description": cell(r[2])})
            found[cell(row[2])] = values
    return found


def main():
    source, out = Path(sys.argv[1]), Path(sys.argv[2])
    out.mkdir(parents=True, exist_ok=True)
    wb = openpyxl.load_workbook(source, data_only=True)
    sheets = {n: [list(r) for r in wb[n].iter_rows(values_only=True)] for n in wb.sheetnames}
    used = set()
    for sheet, name in TABLES:
        fields = read_block(sheets[sheet], name)
        used.update(f["domain"] for f in fields if f["domain"])
        doc = {"table": name, "source_sheet": sheet, "fields": fields}
        (out / f"{name}.json").write_text(
            json.dumps(doc, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
        )
        print(name, len(fields), "fields")
    domains = read_domains(sheets["DOMINIOS"], used)
    missing = used - set(domains)
    if missing:
        raise SystemExit(f"domains not found: {missing}")
    (out / "domains.json").write_text(
        json.dumps(domains, ensure_ascii=False, indent=1) + "\n", encoding="utf-8"
    )
    for d in sorted(domains):
        print(d, len(domains[d]), "values")


main()
