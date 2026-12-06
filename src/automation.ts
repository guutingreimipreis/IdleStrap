import { icon } from "./icons";
import type { Settings } from "./types";

type NumericField = "afkSeconds" | "clickX" | "clickY" | "rejoinMinutes";
type Automation = Pick<Settings, NumericField | "afk" | "afkKey" | "afkClick" | "reconnect" | "rejoin" | "keepAwake">;
export type AutomationDraft = Omit<Automation, NumericField> & Record<NumericField, string>;
const numberFields: NumericField[] = ["afkSeconds", "clickX", "clickY", "rejoinMinutes"];
const keys = ["Space", "Shift", "W", "A", "S", "D"];

export function initialAutomation(settings: Settings): AutomationDraft {
  return {
    afk: settings.afk, afkSeconds: String(settings.afkSeconds), afkKey: settings.afkKey, afkClick: settings.afkClick,
    clickX: String(settings.clickX), clickY: String(settings.clickY), reconnect: settings.reconnect,
    rejoin: settings.rejoin, rejoinMinutes: String(settings.rejoinMinutes), keepAwake: settings.keepAwake,
  };
}

export function readAutomation(form: HTMLFormElement): AutomationDraft {
  const field = (name: string) => form.elements.namedItem(name) as HTMLInputElement;
  return {
    afk: field("afk").checked, afkSeconds: field("afkSeconds").value, afkKey: field("afkKey").value,
    afkClick: field("afkMode").value === "click", clickX: field("clickX").value, clickY: field("clickY").value,
    reconnect: field("reconnect").checked, rejoin: field("rejoin").checked,
    rejoinMinutes: field("rejoinMinutes").value, keepAwake: field("keepAwake").checked,
  };
}

export function automationValues(draft: AutomationDraft, saved: Settings): Automation {
  const active = {
    afkSeconds: draft.afk,
    clickX: draft.afk && draft.afkClick,
    clickY: draft.afk && draft.afkClick,
    rejoinMinutes: draft.rejoin,
  };
  const numbers = Object.fromEntries(numberFields.map(key =>
    [key, active[key] ? Number(draft[key]) : saved[key]])) as Record<NumericField, number>;
  return { ...draft, ...numbers, afkKey: draft.afk && !draft.afkClick ? draft.afkKey : saved.afkKey };
}

const checked = (on: boolean) => on ? " checked" : "";
const hidden = (on: boolean) => on ? " hidden disabled" : "";

function cardToggle(name: string, title: string, description: string, on: boolean, symbol: "automation" | "sessions" | "play" | "live") {
  return '<label class="automation-title toggle"><span class="settings-card-icon">' + icon(symbol) + '</span>' +
    '<span class="automation-copy"><strong>' + title + '</strong><small>' + description + '</small></span>' +
    '<input type="checkbox" name="' + name + '" aria-label="' + title + '"' + checked(on) + '></label>';
}

export function automationForm(draft: AutomationDraft, accountCount: number, pending: boolean) {
  return '<form id="automation-form" class="automation-layout"><div class="panel automation-list">' +
    '<section class="automation-card afk-card">' +
    cardToggle("afk", "Ativar Anti-AFK", "Envia uma tecla ou clique nas contas que permitem Anti-AFK.", draft.afk, "automation") +
    '<p class="automation-count">' + accountCount + (accountCount === 1 ? " conta permite" : " contas permitem") + ' Anti-AFK.</p>' +
    '<fieldset class="automation-options afk-options" data-auto-afk' + hidden(!draft.afk) + '><legend>Como enviar</legend>' +
    '<div class="afk-method"><label><input type="radio" name="afkMode" value="key"' + checked(!draft.afkClick) + '> Tecla</label>' +
    '<label><input type="radio" name="afkMode" value="click"' + checked(draft.afkClick) + '> Clique</label></div>' +
    '<label>Intervalo (segundos)<input name="afkSeconds" type="number" min="15" max="1800" value="' + draft.afkSeconds + '" required></label>' +
    '<fieldset class="afk-fields" data-afk-mode="key"' + hidden(draft.afkClick) + '><legend class="sr-only">Tecla usada</legend>' +
    '<label>Tecla<select name="afkKey">' + keys.map(key =>
      '<option value="' + key + '"' + (key === draft.afkKey ? " selected" : "") + '>' + (key === "Space" ? "Espaço" : key) + '</option>').join("") + '</select></label></fieldset>' +
    '<fieldset class="afk-fields" data-afk-mode="click"' + hidden(!draft.afkClick) + '><legend>Ponto do clique</legend>' +
    '<div class="inline-form"><label>Posição X<input name="clickX" type="number" min="0" max="1000" value="' + draft.clickX +
    '" required></label><label>Posição Y<input name="clickY" type="number" min="0" max="1000" value="' + draft.clickY +
    '" required></label></div><p>De 0 a 1000, a partir do canto superior esquerdo. 500 em cada eixo é o centro.</p></fieldset></fieldset></section>' +
    '<section class="automation-card">' +
    cardToggle("reconnect", "Reconectar após queda", "Tenta voltar ao destino salvo de todas as contas.", draft.reconnect, "sessions") + '</section>' +
    '<section class="automation-card">' +
    cardToggle("rejoin", "Ativar Auto Rejoin", "Reabre periodicamente apenas as contas alternativas.", draft.rejoin, "play") +
    '<fieldset class="automation-options" data-auto-rejoin' + hidden(!draft.rejoin) + '><legend>Intervalo de reinício</legend>' +
    '<label>Intervalo do Auto Rejoin (minutos)<input name="rejoinMinutes" type="number" min="1" max="1440" value="' + draft.rejoinMinutes + '" required></label></fieldset></section>' +
    '<section class="automation-card">' +
    cardToggle("keepAwake", "Manter o PC acordado", "Evita a suspensão enquanto a automação está trabalhando.", draft.keepAwake, "live") + '</section></div>' +
    '<div class="automation-save"><p data-automation-state role="status">' + (pending ? "Alterações pendentes" : "Automação salva") +
    '</p><div class="row"><button type="button" class="quiet" data-action="automation-reset"' + (pending ? '' : ' disabled') +
    '>Descartar</button><button class="primary" data-automation-save' + (pending ? '' : ' disabled') + '>Salvar automação</button></div></div></form>';
}

export function updateAutomation(form: HTMLFormElement, draft: AutomationDraft, pending: boolean) {
  for (const [selector, off] of [
    ["[data-auto-afk]", !draft.afk], ["[data-auto-rejoin]", !draft.rejoin],
    ['[data-afk-mode="click"]', !draft.afkClick], ['[data-afk-mode="key"]', draft.afkClick],
  ] as const) {
    const group = form.querySelector<HTMLFieldSetElement>(selector);
    if (group) group.hidden = group.disabled = off;
  }
  const status = form.querySelector("[data-automation-state]")!;
  status.textContent = pending ? "Alterações pendentes" : "Automação salva";
  form.querySelectorAll<HTMLButtonElement>("[data-automation-save], [data-action=automation-reset]")
    .forEach(button => { button.disabled = !pending; });
}
