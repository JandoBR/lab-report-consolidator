"""Generate `stability-01.xlsx`, the synthetic stability annex.

Regenerate with:

    uv run --with openpyxl python tests/fixtures/generate_stability.py
"""

import datetime

from openpyxl import Workbook

CAMPAIGNS = [
    "MONITOREO LBASE 2024",
    "MONITOREO MARZO 2026 SEMANA 4",
    "MONITOREO ABRIL SEMANA 1",
    "MONITOREO ABRIL SEMANA 2",
    "MONITOREO MAYO SEMANA 1",
    "MONITOREO MAYO SEMANA 2",
]
VALUES = [
    [(100.000, 200.000, 50.000), (110.000, 210.000, 60.000)],
    [(100.000, 200.000, 50.000), (110.000, 210.000, 60.000)],
    [(100.005, 200.000, 50.000), (110.000, 210.000, 60.000)],
    [(100.025, 200.000, 50.020), (110.000, 210.000, 60.000)],
    [(100.026, 200.000, 50.021), (110.000, 210.000, 60.000)],
    [(100.027, 200.000, 50.022), (110.000, 210.000, 60.000)],
]


def main():
    workbook = Workbook()
    mesh = workbook.active
    mesh.title = "MALLA"
    for index, label in enumerate(CAMPAIGNS):
        mesh.cell(1, index * 5 + 1, label)
    for index in range(len(CAMPAIGNS)):
        mesh.cell(2, index * 5 + 2, "VASO 1")
        for offset, header in enumerate(["PUNTO", "NORTE", "ESTE", "COTA"]):
            mesh.cell(3, index * 5 + offset + 1, header)
    for row, (base, *_rest) in enumerate(VALUES[0], start=4):
        point = f"M # {row - 3}"
        for index, campaign in enumerate(CAMPAIGNS):
            mesh.cell(row, index * 5 + 1, point)
            north, east, cota = VALUES[index][row - 4]
            mesh.cell(row, index * 5 + 2, north)
            mesh.cell(row, index * 5 + 3, east)
            mesh.cell(row, index * 5 + 4, cota)

    piezo = workbook.create_sheet("PIEZOMETROS")
    piezo.cell(1, 2, "PIEZÓMETROS ELÉCTRICOS")
    for column, header in enumerate(
        [
            "PIEZOMETRO",
            "Fecha instalación",
            "Cota instalación (m.s.n.m.)",
            "Profundidad (m)",
            "PRESION (m.c.a.)",
        ],
        start=2,
    ):
        piezo.cell(2, column, header)
    piezo.cell(3, 6, datetime.datetime(2026, 4, 22))
    piezo.cell(3, 7, datetime.datetime(2026, 5, 20))
    piezo.cell(4, 2, "PZ-1")
    piezo.cell(4, 3, datetime.datetime(2022, 1, 1))
    piezo.cell(4, 4, 44.4)
    piezo.cell(4, 5, 13.6)
    piezo.cell(4, 6, 1.43)
    piezo.cell(4, 7, 1.59)
    workbook.save("tests/fixtures/stability-01.xlsx")


if __name__ == "__main__":
    main()
