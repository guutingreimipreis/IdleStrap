export type Appearance = { text: string; surface: string; background: string; sonar: string; buttons: string };

function palette(text: string, surface: string, background: string, sonar: string, buttons: string): Appearance {
  return { text, surface, background, sonar, buttons };
}

export const presets = [
  { name: "Bosque", colors: palette("#f4f0e8", "#171d19", "#0d1110", "#d4b886", "#ebcc91") },
  { name: "Oceano", colors: palette("#eff6ff", "#162438", "#091426", "#579de6", "#97caff") },
  { name: "Lavanda", colors: palette("#f9f3ff", "#251b34", "#160f22", "#ae74ec", "#d9b2fa") },
  { name: "Rubi", colors: palette("#fff0ed", "#2d1a20", "#1b1014", "#dd667b", "#ff9d9a") },
  { name: "Cobre", colors: palette("#fff1e2", "#2f211a", "#1b120d", "#cf8957", "#f5b378") },
  { name: "Menta", colors: palette("#eafcf7", "#142723", "#091915", "#55bba3", "#91e5cd") },
  { name: "Ardósia", colors: palette("#eef3f7", "#22262c", "#121519", "#8694a8", "#bfcbd9") },
  { name: "Aurora", colors: palette("#effaff", "#172634", "#0e1528", "#7885f4", "#8ee2f7") },
  { name: "Oliva", colors: palette("#f9f9e9", "#242819", "#151a0d", "#a4b455", "#d4dc90") },
  { name: "Marfim", colors: palette("#2c261d", "#f0e7d6", "#e1d4bc", "#91714b", "#725034") },
];

export const defaultAppearance = presets[0].colors;
const fields: [keyof Appearance, string][] = [
  ["text", "Fonte"], ["surface", "Fundo dos painéis"], ["background", "Fundo da janela"],
  ["sonar", "Ondas do sonar"], ["buttons", "Botões"],
];

function luminance(hex: string) {
  const channels = [1, 3, 5].map(index => parseInt(hex.slice(index, index + 2), 16) / 255)
    .map(value => value <= .04045 ? value / 12.92 : ((value + .055) / 1.055) ** 2.4);
  return .2126 * channels[0] + .7152 * channels[1] + .0722 * channels[2];
}

function contrast(first: string, second: string) {
  const a = luminance(first);
  const b = luminance(second);
  return (Math.max(a, b) + .05) / (Math.min(a, b) + .05);
}

function readableInk(background: string) {
  return contrast("#090909", background) >= contrast("#ffffff", background) ? "#090909" : "#ffffff";
}

export function applyAppearance(colors: Appearance) {
  const style = document.documentElement.style;
  if (fields.every(([key]) => style.getPropertyValue("--theme-" + key) === colors[key])) return;
  const sonarChanged = style.getPropertyValue("--theme-sonar") !== colors.sonar;
  for (const [key] of fields) style.setProperty("--theme-" + key, colors[key]);
  style.setProperty("--button-ink", readableInk(colors.buttons));
  const focus = contrast(colors.buttons, colors.surface) >= 3 ? colors.buttons : readableInk(colors.surface);
  style.setProperty("--focus", focus);
  style.setProperty("--green", luminance(colors.surface) > .45 ? "#246b4c" : "#91d3b1");
  style.setProperty("--danger", luminance(colors.surface) > .45 ? "#902e2a" : "#ffb3ae");
  style.colorScheme = luminance(colors.background) > .45 ? "light" : "dark";
  if (sonarChanged) document.dispatchEvent(new CustomEvent("sonar-color", { detail: colors.sonar }));
}

export function appearanceForm() {
  return '<form id="appearance-form" class="panel pad appearance-panel">' +
    '<div class="appearance-heading"><div><h2>Temas e cores</h2><p>Escolha um tema ou ajuste cada cor.</p></div><span id="palette-edit-state" role="status"></span></div>' +
    '<div class="appearance-layout"><div class="palette-gallery"><h3>Temas prontos</h3><div class="preset-grid" role="group" aria-label="Temas prontos">' + presets.map((preset, index) =>
      '<button type="button" data-action="theme-preset" data-index="' + index +
      '" aria-pressed="false"><span class="theme-preview" aria-hidden="true"><i></i><b></b></span><span>' + preset.name + '</span></button>').join("") + '</div>' +
    '</div><section class="palette-demo" aria-labelledby="palette-demo-title"><div class="appearance-heading"><h3 id="palette-demo-title">Prévia do tema</h3><span id="palette-name"></span></div>' +
    '<div class="palette-demo-stage"><div class="palette-demo-card"><i aria-hidden="true"></i><strong>Conta pronta</strong><small>Jogo selecionado</small><span>Entrar no jogo</span></div></div>' +
    '<p id="palette-contrast"></p></section></div>' +
    '<h3>Ajustes de cor</h3>' +
    '<div class="color-grid">' + fields.map(([key, label]) => '<label>' + label +
      '<span class="color-value"><input type="color" name="' + key + '"><code data-color-value="' + key + '"></code></span></label>').join("") + '</div>' +
    '<div class="row end palette-actions"><button class="quiet" type="button" data-action="theme-reset">Descartar alterações</button><button class="primary" data-save-colors>Salvar cores</button></div></form>';
}

export function updateAppearanceForm(form: HTMLFormElement, colors: Appearance, saved: Appearance, fill: boolean) {
  const changed = fields.some(([key]) => colors[key].toLowerCase() !== saved[key].toLowerCase());
  for (const [key] of fields) {
    if (fill) (form.elements.namedItem(key) as HTMLInputElement).value = colors[key];
    form.querySelector('[data-color-value="' + key + '"]')!.textContent = colors[key].toUpperCase();
  }
  let current = "Personalizado";
  for (const button of form.querySelectorAll<HTMLButtonElement>("[data-action=theme-preset]")) {
    const preset = presets[Number(button.dataset.index)];
    const active = fields.every(([key]) => preset.colors[key].toLowerCase() === colors[key].toLowerCase());
    button.setAttribute("aria-pressed", String(active));
    if (active) current = preset.name;
    for (const [key] of fields) button.style.setProperty("--preview-" + key, preset.colors[key]);
  }
  form.querySelector("#palette-name")!.textContent = current;
  form.querySelector("#palette-edit-state")!.textContent = changed ? "Prévia · ainda não salva" : "Cores salvas";
  form.querySelectorAll<HTMLButtonElement>("[data-save-colors], [data-action=theme-reset]").forEach(button => {
    button.disabled = !changed;
  });
  const ratio = contrast(colors.text, colors.surface);
  const indicator = form.querySelector<HTMLElement>("#palette-contrast")!;
  indicator.classList.toggle("contrast-low", ratio < 4.5);
  indicator.textContent = ratio < 4.5
    ? "Contraste baixo. Ajuste a cor da fonte ou do painel para facilitar a leitura."
    : "Contraste do texto nos painéis: " + ratio.toLocaleString("pt-BR", { maximumFractionDigits: 1 }) + ":1";
}

export function readAppearanceForm(form: HTMLFormElement): Appearance {
  return Object.fromEntries(fields.map(([key]) => [key, (form.elements.namedItem(key) as HTMLInputElement).value])) as Appearance;
}
