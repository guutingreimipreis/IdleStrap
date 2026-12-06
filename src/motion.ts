export function installMotion() {
  const reduced = matchMedia("(prefers-reduced-motion: reduce)");
  let scroller: Element | undefined;
  let destination = 0;
  let frame = 0;
  let last = 0;

  function reset() {
    cancelAnimationFrame(frame);
    frame = 0;
    scroller = undefined;
    last = 0;
  }

  function step(time: number) {
    if (!scroller?.isConnected || reduced.matches) return reset();
    destination = Math.min(destination, Math.max(0, scroller.scrollHeight - scroller.clientHeight));
    const current = scroller.scrollTop;
    const remaining = destination - current;
    if (Math.abs(remaining) <= 2) {
      scroller.scrollTo({ top: destination, behavior: "instant" });
      return reset();
    }
    const elapsed = last ? Math.min(40, time - last) : 16;
    last = time;
    const distance = Math.sign(remaining) * Math.max(1, Math.abs(remaining) * (1 - Math.exp(-elapsed / 62)));
    scroller.scrollTo({ top: current + distance, behavior: "instant" });
    frame = requestAnimationFrame(step);
  }

  window.addEventListener("wheel", event => {
    if (event.defaultPrevented || reduced.matches || event.ctrlKey || event.shiftKey || event.altKey ||
      Math.abs(event.deltaX) >= Math.abs(event.deltaY) ||
      (event.deltaMode === WheelEvent.DOM_DELTA_PIXEL && Math.abs(event.deltaY) < 96) ||
      !(event.target instanceof Element) || event.target.closest("select, textarea, input[type=number]")) {
      reset();
      return;
    }
    const modal = event.target.closest("dialog[open]");
    let target: Element | null = event.target;
    while (target && target !== document.body) {
      if (target.scrollHeight > target.clientHeight && /^(auto|scroll)$/.test(getComputedStyle(target).overflowY)) break;
      if (target === modal) return;
      target = target.parentElement;
    }
    target = target && target !== document.body ? target : document.scrollingElement;
    if (!target) return;
    if (scroller !== target) {
      reset();
      scroller = target;
      destination = target.scrollTop;
    }
    const multiplier = event.deltaMode === WheelEvent.DOM_DELTA_LINE ? 38 :
      event.deltaMode === WheelEvent.DOM_DELTA_PAGE ? target.clientHeight : 1;
    const next = Math.max(0, Math.min(target.scrollHeight - target.clientHeight, destination + event.deltaY * multiplier));
    if (next === destination) return;
    event.preventDefault();
    destination = next;
    if (!frame) frame = requestAnimationFrame(step);
  }, { passive: false });
  window.addEventListener("pointerdown", reset, true);
  window.addEventListener("keydown", reset, true);
  reduced.addEventListener("change", reset);
}
