import { useEffect } from "react";
import type { RefObject } from "react";

/// Step of the scroll for each arrow key, in pixels.
const STEP = 90;

/// Looks upwards for the container with scroll on the requested axis.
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

/// Scrolls with the arrow keys smoothly. It uses the element under the cursor
/// to choose which container to move; if there is none, `fallback`. It does
/// nothing while typing in a field.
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
