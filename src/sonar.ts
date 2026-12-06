type Pulse = { x: number; y: number; started: number };

const clickSpeed = .7;
const interval = 74 / clickSpeed;
const duration = 960 / clickSpeed;
const ringCount = 3;
const pixelBudget = 3840 * 2160;

export function installSonar() {
  const canvas = document.querySelector<HTMLCanvasElement>("#sonar")!;
  const background = document.querySelector<SVGSVGElement>("#sonar-rings")!;
  const rings = background.querySelector("g")!;
  const context = canvas.getContext("2d");
  if (!context) return;
  const reduced = window.matchMedia("(prefers-reduced-motion: reduce)");
  let pulses: Pulse[] = [];
  let width = 0;
  let height = 0;
  let frame = 0;
  let color = "#d4b886";

  function drawRings() {
    background.setAttribute("viewBox", `0 0 ${width} ${height}`);
    const fragment = document.createDocumentFragment();
    for (let radius = 42; radius < Math.hypot(width, height * 1.4); radius += 35) {
      const ellipse = document.createElementNS("http://www.w3.org/2000/svg", "ellipse");
      ellipse.setAttribute("cx", String(width * .84));
      ellipse.setAttribute("cy", String(-height * .18));
      ellipse.setAttribute("rx", String(radius));
      ellipse.setAttribute("ry", String(radius * .83));
      fragment.append(ellipse);
    }
    rings.replaceChildren(fragment);
  }

  function size() {
    const measured = canvas.getBoundingClientRect();
    width = Math.max(1, measured.width);
    height = Math.max(1, measured.height);
    const scale = Math.min(window.devicePixelRatio || 1, 3, Math.sqrt(pixelBudget / (width * height)));
    canvas.width = Math.round(width * scale);
    canvas.height = Math.round(height * scale);
    context!.setTransform(canvas.width / width, 0, 0, canvas.height / height, 0, 0);
    drawRings();
    if (pulses.length) redraw();
  }

  function redraw() {
    if (!frame && !document.hidden) frame = requestAnimationFrame(draw);
  }

  function draw(now: number) {
    frame = 0;
    pulses = pulses.filter(pulse => now - pulse.started < duration + (ringCount - 1) * interval);
    const ctx = context!;
    ctx.clearRect(0, 0, width, height);
    ctx.strokeStyle = color;
    for (const pulse of pulses) {
      const movement = pulse.x < width / 2 ? 1 : -1;
      for (let ring = 0; ring < ringCount; ring++) {
        const t = (now - pulse.started - ring * interval) / duration;
        if (t <= 0 || t >= 1) continue;
        const expansion = t * t * (3 - 2 * t);
        ctx.globalAlpha = .42 * Math.min(1, t * 9) * (1 - t) ** 1.5;
        ctx.lineWidth = 1.35 - t * .3;
        ctx.beginPath();
        ctx.arc(pulse.x + movement * 31 * expansion, pulse.y + 6 * expansion,
          7 + Math.min(420, width * .4) * expansion, 0, Math.PI * 2);
        ctx.stroke();
      }
    }
    ctx.globalAlpha = 1;
    if (pulses.length) redraw();
  }

  window.addEventListener("resize", size);
  function watchPixelRatio() {
    const resolution = window.matchMedia(`(resolution: ${window.devicePixelRatio}dppx)`);
    resolution.addEventListener("change", () => {
      size();
      watchPixelRatio();
    }, { once: true });
  }
  watchPixelRatio();
  function clearPulses() {
    pulses = [];
    cancelAnimationFrame(frame);
    frame = 0;
    context!.clearRect(0, 0, width, height);
  }
  document.addEventListener("visibilitychange", () => { if (document.hidden) clearPulses(); });
  reduced.addEventListener("change", clearPulses);
  document.addEventListener("sonar-color", event => {
    color = (event as CustomEvent<string>).detail;
    if (pulses.length) redraw();
  });
  document.addEventListener("pointerdown", event => {
    if (event.button !== 0 || reduced.matches) return;
    pulses.push({ x: event.clientX, y: event.clientY, started: performance.now() });
    if (pulses.length > 4) pulses.shift();
    redraw();
  });
  size();
}
