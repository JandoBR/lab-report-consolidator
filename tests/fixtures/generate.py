"""Generate the synthetic PDF fixtures used by the integration tests.

They mimic the shape of a lab report (a grid with metadata rows, a header and
data rows) without any real client or site data.

Regenerate with:

    uv run --with reportlab python tests/fixtures/generate.py
"""

from reportlab.lib import colors
from reportlab.lib.pagesizes import A4
from reportlab.lib.styles import getSampleStyleSheet
from reportlab.platypus import PageBreak, Paragraph, SimpleDocTemplate, Spacer, Table, TableStyle


def grid(rows, col_widths=None):
    table = Table(rows, colWidths=col_widths, hAlign="LEFT")
    table.setStyle(
        TableStyle(
            [
                ("GRID", (0, 0), (-1, -1), 0.7, colors.black),
                ("FONTSIZE", (0, 0), (-1, -1), 8),
                ("VALIGN", (0, 0), (-1, -1), "MIDDLE"),
                ("LEFTPADDING", (0, 0), (-1, -1), 3),
                ("RIGHTPADDING", (0, 0), (-1, -1), 3),
            ]
        )
    )
    return table


def lab(path, sample_code, client_ref, rows, pages=1):
    head = ["VARIABLE", "RESULTADO", "UNIDAD", "MÉTODO"]
    meta = [
        ["Código Muestra", sample_code, "", ""],
        ["Referencia Cliente", client_ref, "", ""],
    ]
    doc = SimpleDocTemplate(path, pagesize=A4)
    story = [Paragraph("INFORME DE ENSAYO", getSampleStyleSheet()["Heading2"]), Spacer(1, 6)]
    if pages == 1:
        story.append(grid(meta + [head] + rows))
    else:
        half = (len(rows) + 1) // 2
        story.append(grid(meta + [head] + rows[:half]))
        story.extend([PageBreak(), grid([head] + rows[half:])])
    doc.build(story)


LAB_ROWS = [
    ["pH", "7,2", "unidades", "SM 4500"],
    ["CONDUCTIVIDAD", "850", "uS/cm", "SM 2510"],
    ["DBO5", "2,85", "mg/L", "SM 5210"],
    ["DQO", "30", "mg/L", "SM 5220"],
    ["SST", "40", "mg/L", "SM 2540"],
    ["OD", "6,5", "mg/L", "SM 4500-O"],
    ["TURBIDEZ", "5", "NTU", "SM 2130"],
    ["DUREZA", "200", "mg/L", "SM 2340"],
    ["ALCALINIDAD", "150", "mg/L", "SM 2320"],
    ["ALUMINIO TOTAL", "2", "mg/L", "SM 3111"],
    ["CLORUROS", "84,2", "mg/L", "SM 4500-Cl"],
    ["MERCURIO TOTAL", "0,001", "mg/L", "SM 3112"],
    ["COLIFORMES TOTALES", "1200", "UFC/100mL", "SM 9222"],
    ["COLIFORMES FECALES", "500", "UFC/100mL", "SM 9222"],
]

BIOGAS_HEAD = [
    "Fuentes",
    "T°C",
    "CH mg/m3 4",
    "CO mg/m3 2",
    "O mg/m3 2",
    "H S mg/m3 2",
    "CO mg/m3",
    "Velocidad m/s",
    "Caudal m3/h",
    "LEL %",
]
BIOGAS_ROWS = [
    ["CHIMENEA 1", "31,0", "19.878,9", "54.721,9", "95.251,3", "0,1", "0,0", "0,038", "2,50", "0,1"],
    ["CHIMENEA 2", "27,3", "19.357,5", "59.729,1", "85.700,2", "0,1", "0,0", "0,19", "12,48", "0,0"],
]


def biogas(path, head, rows):
    doc = SimpleDocTemplate(path, pagesize=A4)
    summary = [
        ["Contaminante", "Mínimo", "Máximo", "Promedio"],
        ["CH4", "19.357,5", "19.878,9", "19.618,2"],
    ]
    story = [
        Paragraph("BIOGAS MONITORING", getSampleStyleSheet()["Heading2"]),
        Spacer(1, 6),
        grid([head] + rows),
        Spacer(1, 12),
        grid(summary),
    ]
    doc.build(story)


def sections(path):
    rows = [
        ["Bloque A", "", "", ""],
        ["Fuentes", "LEL %", "Caudal m3/h", ""],
        ["CHIMENEA 1", "0,1", "2,50", ""],
        ["Bloque B", "", "", ""],
        ["CHIMENEA 2", "0,0", "12,48", ""],
    ]
    doc = SimpleDocTemplate(path, pagesize=A4)
    doc.build(
        [
            Paragraph("BIOGAS MONITORING", getSampleStyleSheet()["Heading2"]),
            Spacer(1, 6),
            grid(rows),
        ]
    )


def extra(path, sample_code, client_ref):
    rows = [
        ["Código Muestra", sample_code, ""],
        ["Referencia Cliente", client_ref, ""],
        ["PARAMETRO", "RESULTADO", "UNIDAD"],
        ["MOLIBDENO", "0,5", "mg/L"],
    ]
    doc = SimpleDocTemplate(path, pagesize=A4)
    doc.build(
        [
            Paragraph("INFORME DE ENSAYO", getSampleStyleSheet()["Heading2"]),
            Spacer(1, 6),
            grid(rows),
        ]
    )




def air(path):
    """Air report: two daily tables whose captions say PM10 and PM2.5."""
    styles = getSampleStyleSheet()
    pm10 = [
        ["Fecha", "Estación 1. Punto A", "Estación 2. Punto B", "Estación 3. Punto C"],
        ["12/03/2026", "30,00", "40,00", "26,00"],
        ["13/03/2026", "25,00", "47,00", "44,00"],
    ]
    pm25 = [
        ["Fecha", "Estación 1. Punto A", "Estación 2. Punto B", "Estación 3. Punto C"],
        ["12/03/2026", "6,00", "4,00", "5,00"],
        ["13/03/2026", "4,00", "5,00", "4,00"],
    ]
    doc = SimpleDocTemplate(path, pagesize=A4)
    doc.build(
        [
            Paragraph("INFORME TÉCNICO DE ESTUDIO DE CALIDAD DE AIRE", styles["Heading2"]),
            Spacer(1, 6),
            Paragraph("Tabla 11. Resultados diarios – PM10", styles["Normal"]),
            Spacer(1, 4),
            grid(pm10),
            Spacer(1, 18),
            Paragraph("Tabla 15. Resultados diarios – PM2.5", styles["Normal"]),
            Spacer(1, 4),
            grid(pm25),
        ]
    )


def main():
    lab("tests/fixtures/lab-01.pdf", "1001", "pozo 1", LAB_ROWS)
    extra("tests/fixtures/lab-01-extra.pdf", "1001", "pozo 1")
    lab("tests/fixtures/lab-02.pdf", "1002", "pozo 2", LAB_ROWS)
    lab("tests/fixtures/surface-01.pdf", "2001", "superficial 1", LAB_ROWS)
    lab("tests/fixtures/runoff-01.pdf", "3001", "escorrentia 1", LAB_ROWS)
    lab("tests/fixtures/collector-01.pdf", "4001", "colector 1", LAB_ROWS)
    lab("tests/fixtures/leachate-01.pdf", "5001", "lixiviado 1", LAB_ROWS)
    lab("tests/fixtures/pozo-split-01.pdf", "6001", "pozo 6", LAB_ROWS, pages=2)
    biogas("tests/fixtures/biogas-01.pdf", BIOGAS_HEAD, BIOGAS_ROWS)
    sections("tests/fixtures/sections-01.pdf")
    air("tests/fixtures/air-01.pdf")


if __name__ == "__main__":
    main()
