import { useEffect, useRef } from "react";
import { continueRender, delayRender } from "remotion";

export type SeenText = {
  text: string;
  /** Letter height on the frame, in px. */
  px: number;
  /** Marked with data-line: the viewer has to read all of it. */
  line: boolean;
  /** Marked with data-small: small print, or furniture nobody reads. */
  small: boolean;
  inFrame: boolean;
  /** Runs over the frame's left or right edge. */
  cutSideways: boolean;
  /** Its upper and lower edges on the frame, in px. */
  top: number;
  bottom: number;
  /** Something else is drawn over part of it. */
  covered: boolean;
};

export type Layout = { texts: SeenText[]; lastLineShown: boolean | null };

/** Says where every text ended up, once the frame is finished. Read by
 *  scripts/check-layout.mjs. */
export const LayoutProbe: React.FC<{ width: number; height: number }> = ({
  width,
  height,
}) => {
  const ref = useRef<HTMLDivElement>(null);
  useEffect(() => {
    const handle = delayRender("layout probe");
    const wait = () => {
      const handles = (
        window as unknown as { remotion_delayRenderHandles: number[] }
      ).remotion_delayRenderHandles;
      if (handles.some((h) => h !== handle)) return void setTimeout(wait, 10);
      // Two frames, so what the last handle set has been laid out.
      requestAnimationFrame(() =>
        requestAnimationFrame(() => {
          const frame = ref.current?.parentElement;
          if (frame) {
            const layout = measure(frame, width, height);
            console.log(`LAYOUT ${JSON.stringify(layout)}`);
          }
          continueRender(handle);
        }),
      );
    };
    wait();
  }, [width, height]);
  return <div ref={ref} />;
};

function measure(frame: HTMLElement, width: number, height: number): Layout {
  const origin = frame.getBoundingClientRect();
  const zoom = origin.width / width;
  const shown = (r: DOMRect) =>
    r.left >= origin.left - 1 &&
    r.top >= origin.top - 1 &&
    r.right <= origin.left + width * zoom + 1 &&
    r.bottom <= origin.top + height * zoom + 1;
  const touches = (r: DOMRect) =>
    r.right > origin.left &&
    r.bottom > origin.top &&
    r.left < origin.left + width * zoom &&
    r.top < origin.top + height * zoom;
  const covered = (r: DOMRect, owner: Element) =>
    [0.02, 0.25, 0.5, 0.75, 0.98].some((part) => {
      const x = r.left + r.width * part;
      const top = document.elementFromPoint(x, r.top + r.height / 2);
      return !top || !(owner.contains(top) || top.contains(owner));
    });

  const texts: SeenText[] = [];
  const walker = document.createTreeWalker(frame, NodeFilter.SHOW_TEXT);
  while (walker.nextNode()) {
    const node = walker.currentNode as Text;
    const owner = node.parentElement;
    // A word marked data-leaving is falling out of the picture on purpose.
    if (!owner || !node.data.trim() || owner.closest("[data-leaving]"))
      continue;
    const range = document.createRange();
    range.selectNodeContents(node);
    const line = owner.closest("[data-line]") !== null;
    // A line to read counts even where all of it is outside the frame.
    const rects = [...range.getClientRects()].filter(
      (r) => r.width > 0 && (line || touches(r)),
    );
    if (!rects.length) continue;
    texts.push({
      text: node.data.trim(),
      px:
        (parseFloat(getComputedStyle(owner).fontSize) * scaleOf(owner)) / zoom,
      line,
      small: owner.closest("[data-small]") !== null,
      inFrame: rects.every(shown),
      cutSideways: rects.some(
        (r) =>
          r.left < origin.left - 1 || r.right > origin.left + width * zoom + 1,
      ),
      top: (Math.min(...rects.map((r) => r.top)) - origin.top) / zoom,
      bottom: (Math.max(...rects.map((r) => r.bottom)) - origin.top) / zoom,
      covered: line && rects.some((r) => covered(r, owner)),
    });
  }
  return { texts, lastLineShown: lastLineShown(frame, shown) };
}

/** How much larger than its layout size an element is drawn. */
function scaleOf(element: Element): number {
  let box: Element | null = element;
  while (box && !(box instanceof HTMLElement && box.offsetWidth > 0)) {
    box = box.parentElement;
  }
  return box
    ? box.getBoundingClientRect().width / (box as HTMLElement).offsetWidth
    : 1;
}

/** Whether the last words on Aedo's card can be read. Null without a card. */
function lastLineShown(
  frame: HTMLElement,
  shown: (r: DOMRect) => boolean,
): boolean | null {
  const card = frame.querySelector(".overflow-y-auto");
  const text = [...(card?.querySelectorAll("p") ?? [])].at(-1);
  const node = text?.lastChild;
  if (!card || !(node instanceof Text)) return null;
  const range = document.createRange();
  range.setStart(node, Math.max(0, node.length - 12));
  range.setEnd(node, node.length);
  const window = card.getBoundingClientRect();
  return [...range.getClientRects()].every(
    (r) => shown(r) && r.top >= window.top - 1 && r.bottom <= window.bottom + 1,
  );
}
