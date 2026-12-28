import type { PlanCard } from "./plan-manejo-api";

/// Dark and light shade of each card, the ones of the Excel sheet
/// (`crates/engine/src/pma_sheet.rs`).
const SHADES = [
  ["#1f4e78", "#ddebf7"],
  ["#375623", "#e2efda"],
  ["#5b3a86", "#eae2f3"],
  ["#0b6b6b", "#d9f2f2"],
  ["#7f4f24", "#f4e6d8"],
  ["#2f5597", "#dae3f3"],
  ["#4e5d2e", "#ebf1de"],
  ["#44546a", "#e4e7ec"],
];

const cell = "border-b border-r border-gray-300 px-3 py-2 text-left align-top";

/// The management plan as its sheet: card and measure span their actions.
export function PlanTable({ cards }: { cards: PlanCard[] }) {
  return (
    <div className="absolute inset-0 overflow-auto rounded-lg border border-gray-200 bg-white">
      <table className="w-full table-fixed border-separate border-spacing-0 text-sm">
        <colgroup>
          <col className="w-[20%]" />
          <col className="w-[26%]" />
          <col />
        </colgroup>
        <thead>
          <tr>
            {["Nombre de la ficha", "Medida de manejo", "Acciones"].map((title) => (
              <th
                key={title}
                className={`${cell} sticky top-0 z-10 font-bold text-white`}
                style={{ backgroundColor: SHADES[0][0] }}
              >
                {title}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {cards.map((card, position) => {
            const [dark, light] = SHADES[position % SHADES.length];
            const span = card.measures.reduce((total, m) => total + m.actions.length, 0);
            return card.measures.map((measure, at) =>
              measure.actions.map((action, index) => (
                <tr key={`${position}/${at}/${index}`}>
                  {at === 0 && index === 0 ? (
                    <th
                      rowSpan={span}
                      className={`${cell} font-bold text-white`}
                      style={{ backgroundColor: dark }}
                    >
                      <div className="sticky top-12 break-words">
                        {card.code} · {card.name}
                      </div>
                    </th>
                  ) : null}
                  {index === 0 ? (
                    <th
                      rowSpan={measure.actions.length}
                      className={`${cell} font-semibold text-gray-900`}
                      style={{ backgroundColor: light }}
                    >
                      <div className="sticky top-12 break-words">{measure.name}</div>
                    </th>
                  ) : null}
                  <td className={`${cell} whitespace-pre-line break-words text-gray-800`}>
                    {action}
                  </td>
                </tr>
              )),
            );
          })}
        </tbody>
      </table>
    </div>
  );
}
