import { useEffect } from "react";
import type { RefObject } from "react";

/// Paso del desplazamiento con cada flecha, en píxeles.
const STEP = 90;

/// Busca hacia arriba el contenedor con scroll en el eje pedido.
function findScrollable(start: Element | null, axis: "x" | "y"): HTMLElement | null {
  let element: Element | null = start;
  while (element) {
    if (element instanceof HTMLElement) {
      const style = window.getComputedStyle(element);
      const overflow = axis === "y" ? style.overflowY : style.overflowX;
      const scrollable =
        (overflow === "auto" || overflow === "scroll") &&
        (axis === "y"
          ? element.scrollHeight > element.clientHeight + 1
          : element.scrollWidth > element.clientWidth + 1);
      if (scrollable) return element;
    }
    element = element.parentElement;
  }
  return null;
}

/// Desplaza con las flechas de forma suave. Usa el elemento bajo el cursor
/// para elegir qué contenedor mover; si no lo hay, `fallback`. No hace nada
/// mientras se escribe en un campo.
export function useArrowScroll(fallback: RefObject<HTMLElement | null>): void {
  useEffect(() => {
    let pointerX = 0;
    let pointerY = 0;
    let hasPointer = false;

    const onMouseMove = (event: MouseEvent) => {
      pointerX = event.clientX;
      pointerY = event.clientY;
      hasPointer = true;
    };

    const onKeyDown = (event: KeyboardEvent) => {
      const target = event.target as HTMLElement | null;
      if (
        target &&
        (target.isContentEditable ||
          target.tagName === "INPUT" ||
          target.tagName === "TEXTAREA" ||
          target.tagName === "SELECT")
      ) {
        return;
      }
      const vertical = event.key === "ArrowUp" || event.key === "ArrowDown";
      const horizontal = event.key === "ArrowLeft" || event.key === "ArrowRight";
      if (!vertical && !horizontal) return;
      const forward = event.key === "ArrowDown" || event.key === "ArrowRight";

      const under = hasPointer
        ? document.elementFromPoint(pointerX, pointerY)
        : null;
      const scroller =
        findScrollable(under, vertical ? "y" : "x") ?? fallback.current;
      if (!scroller) return;

      event.preventDefault();
      const amount = forward ? STEP : -STEP;
      if (vertical) {
        scroller.scrollBy({ top: amount, behavior: "smooth" });
      } else {
        scroller.scrollBy({ left: amount, behavior: "smooth" });
      }
    };

    window.addEventListener("mousemove", onMouseMove);
    window.addEventListener("keydown", onKeyDown);
    return () => {
      window.removeEventListener("mousemove", onMouseMove);
      window.removeEventListener("keydown", onKeyDown);
    };
  }, [fallback]);
}
