"""Generate the synthetic stability annexes.

- `stability-01.xlsx`: mesh + piezometers of a single quarter (tables 1–4 and
  the pending notes for 5–7).
- `stability-02.xlsx`: mesh with a missing reading, piezometers of two quarters
  (tables 4–6) and two KLION inclinometer points with two surveys (table 7).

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

TWO_QUARTER_CAMPAIGNS = [
    "MONITOREO LBASE 2024",
    "MONITOREO MARZO 2026",
    "MONITOREO MAYO 2026",
]
# The second point has no reading in the last campaign.
TWO_QUARTER_VALUES = [
    [(100.000, 200.000, 50.000), (110.000, 210.000, 60.000)],
    [(100.005, 200.000, 50.000), (110.000, 210.000, 60.000)],
    [(100.030, 200.000, 50.020), None],
]

CURRENT_DATES = [datetime.datetime(2026, 4, 22), datetime.datetime(2026, 5, 20)]
# Two quarters, a text date, an ISO date and an invalid date: the extraction
# must normalise the first two and report the last one instead of dropping it.
TWO_QUARTER_DATES = [
    datetime.datetime(2026, 1, 15),
    "12/02/2026",
    datetime.datetime(2026, 4, 22),
    "2026-05-20",
    "31/02/2026",
]
TWO_QUARTER_PIEZOMETERS = [
    # name, cota, one pressure per date above
    ("PZ-1", 44.4, [1.43, 1.59, 1.80, 2.00, 9.99]),
    ("PZ-2", 50.1, [3.82, 3.31, 1.50, 0.90, None]),
]

INCLINOMETER_DATES = [datetime.datetime(2026, 1, 14), datetime.datetime(2026, 2, 11)]
INCLINOMETER_DEPTHS = [0.50, 1.00, 1.50, 2.00]
# One entry per depth; inside, one (Norte, Este, Resultante) per survey date.
INCLINOMETER_VALUES = {
    "ICP 02": [
        [(11.58, -2.96, 11.95), (11.72, -2.96, 12.09)],
        [(11.34, -2.49, 11.61), (11.48, -2.49, 11.75)],
        [(10.58, -3.48, 11.14), (10.72, -3.48, 11.28)],
        [(10.33, -3.37, 10.87), (10.47, -3.37, 11.01)],
    ],
    "ICP 03": [
        [(-13.24, -5.50, 14.33), (-13.29, -5.50, 14.38)],
        [(-13.62, -5.48, 14.68), (-13.67, -5.48, 14.73)],
        [(-13.88, -5.44, 14.92), (-13.93, -5.44, 14.97)],
        [(-14.02, -5.41, 15.03), (-14.07, -5.41, 15.08)],
    ],
}


def comma(value):
    return f"{value:.2f}".replace(".", ",")


def write_mesh(workbook, campaigns, values):
    mesh = workbook.active
    mesh.title = "MALLA"
    for index, label in enumerate(campaigns):
        mesh.cell(1, index * 5 + 1, label)
    for index in range(len(campaigns)):
        mesh.cell(2, index * 5 + 2, "VASO 1")
        for offset, header in enumerate(["PUNTO", "NORTE", "ESTE", "COTA"]):
            mesh.cell(3, index * 5 + offset + 1, header)
    for row, (base, *_rest) in enumerate(values[0], start=4):
        point = f"M # {row - 3}"
        for index, campaign in enumerate(campaigns):
            mesh.cell(row, index * 5 + 1, point)
            reading = values[index][row - 4]
            if reading is None:
                continue
            north, east, cota = reading
            mesh.cell(row, index * 5 + 2, north)
            mesh.cell(row, index * 5 + 3, east)
            mesh.cell(row, index * 5 + 4, cota)


def write_piezometers(workbook, dates, piezometers):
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
    for offset, date in enumerate(dates):
        piezo.cell(3, 6 + offset, date)
    for row, (name, cota, pressure) in enumerate(piezometers, start=4):
        piezo.cell(row, 2, name)
        piezo.cell(row, 3, datetime.datetime(2022, 1, 1))
        piezo.cell(row, 4, cota)
        piezo.cell(row, 5, 13.6)
        for offset, value in enumerate(pressure):
            if value is not None:
                piezo.cell(row, 6 + offset, value)


def write_inclinometer(workbook, point, date, values):
    sheet = workbook.create_sheet(f"{point} {date:%d-%m}")
    sheet.cell(1, 1, "KLION Report")
    sheet.cell(2, 1, "Propiedades del sitio")
    sheet.cell(3, 1, f"Nombre: {point}")
    sheet.cell(4, 1, "Propiedades del Tubo")
    sheet.cell(5, 1, "Denominación: Casing 1")
    sheet.cell(13, 1, "Inclinometer data elaboration options")
    stamp = f"{date:%d/%m/%Y} 10:43 a. m."
    sheet.cell(17, 1, f"Inclinometer survey of {stamp}")
    sheet.cell(18, 1, f"Fecha/hora: {date:%d/%m/%Y} 10:43:18 a. m.")
    sheet.cell(20, 1, "1a. Profundidad de lectura [m]: 0,50")
    sheet.cell(22, 1, "Valores crudos")
    for column, header in enumerate(
        ["Profundidad [m]", "A1\n[digit]", "A3\n[digit]", "B1\n[digit]", "B3\n[digit]"],
        start=1,
    ):
        sheet.cell(23, column, header)
    for row, depth in enumerate(INCLINOMETER_DEPTHS, start=24):
        sheet.cell(row, 1, comma(depth))
        sheet.cell(row, 2, "-1324,2")
        sheet.cell(row, 3, "0,0")
        sheet.cell(row, 4, "262,2")
        sheet.cell(row, 5, "0,0")
    sheet.cell(29, 3, f"Resultados - Medidas del {stamp}")
    sheet.cell(30, 5, "(Medidas espiralometrica incluida)")
    for column, header in enumerate(
        [
            "Profundidad [m]",
            "Cota altimétrica [m snm]",
            None,
            "Mov. absoluto Norte\n[mm]",
            None,
            "Mov. absoluto Este\n[mm]",
            None,
            "Mov. abs. Resultant e [mm]",
        ],
        start=1,
    ):
        if header:
            sheet.cell(31, column, header)
    for row, depth in enumerate(INCLINOMETER_DEPTHS, start=32):
        north, east, resultant = values[row - 32]
        sheet.cell(row, 1, comma(depth))
        sheet.cell(row, 2, comma(-depth))
        sheet.cell(row, 4, comma(north))
        sheet.cell(row, 6, comma(east))
        sheet.cell(row, 8, comma(resultant))
    sheet.cell(36, 1, "Desplazamiento Norte [mm]")


def single_quarter():
    workbook = Workbook()
    write_mesh(workbook, CAMPAIGNS, VALUES)
    write_piezometers(
        workbook,
        CURRENT_DATES,
        [("PZ-1", 44.4, [1.43, 1.59])],
    )
    workbook.save("tests/fixtures/stability-01.xlsx")


def two_quarters():
    workbook = Workbook()
    write_mesh(workbook, TWO_QUARTER_CAMPAIGNS, TWO_QUARTER_VALUES)
    write_piezometers(workbook, TWO_QUARTER_DATES, TWO_QUARTER_PIEZOMETERS)
    for point, per_depth in INCLINOMETER_VALUES.items():
        for index, date in enumerate(INCLINOMETER_DATES):
            write_inclinometer(
                workbook,
                point,
                date,
                [readings[index] for readings in per_depth],
            )
    workbook.save("tests/fixtures/stability-02.xlsx")


def main():
    single_quarter()
    two_quarters()


if __name__ == "__main__":
    main()
