import { invoke } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { applyAppearance, appearanceForm, defaultAppearance, presets, readAppearanceForm, updateAppearanceForm, type Appearance } from "./appearance";
import { automationForm, automationValues, initialAutomation, readAutomation, updateAutomation, type AutomationDraft } from "./automation";
import { installSonar } from "./sonar";
import { installWindowBar } from "./window-bar";
import { installMotion } from "./motion";
import { syncAccountPhotos } from "./account-photos";
import { releaseNotes } from "./release-notes";
import { icon, type Icon } from "./icons";
import type { Account, AccountPresence, Devices, Game, Presence, Server, Session, Settings, Snapshot, Target, User, Workspace } from "./types";
import "@fontsource-variable/manrope";
import "./style.css";

type Tab = "Contas" | "Jogar" | "Sessões" | "Ao vivo" | "Automação" | "Configurações";
const tabs: Tab[] = ["Contas", "Jogar", "Sessões", "Automação", "Configurações"];
const tabGlyphs: Record<Tab, Icon> = { Contas: "accounts", Jogar: "play", Sessões: "sessions", "Ao vivo": "live", Automação: "automation", Configurações: "settings" };
const overlay = window.location.hostname !== "localhost" || "__TAURI_INTERNALS__" in window
  ? getCurrentWindow().label === "overlay" : false;
const app = document.querySelector<HTMLDivElement>("#app")!;
const notice = document.querySelector<HTMLDivElement>("#notice")!;
const noticeMessage = notice.querySelector<HTMLElement>("[data-notice-message]")!;
const noticeCount = notice.querySelector<HTMLElement>(".notice-count")!;
document.body.dataset.window = overlay ? "overlay" : "main";
const selected = new Set<number>();
const prevented = new Map<number, string>();
let state: Snapshot | undefined;
let devices: Devices = { versions: [], monitors: [] };
let tab: Tab = "Contas";
let search = "";
let launchInput = "";
let job = "";
let selectedTarget: Target | null = null;
let found: Server[] = [];
let friends: [User, Presence][] = [];
let editing: number | null = null;
let live = true;
let capturing = false;
let captureIndex = 0;
type PreviewWindow = [pid: number, handle: number];
const previewKey = ([pid, handle]: PreviewWindow) => pid + "-" + handle;
let previews: PreviewWindow[] = [];
const previewFrames = new Map<string, string>();
let noticeTimer = 0;
let noticeRepeats = 0;
let lastError = "";
let pageVersion = 0;
let renderedTab: Tab | undefined;
let appearanceDraft: Appearance | undefined;
let automationDraft: AutomationDraft | undefined;
let robloxSettingsLoad: Promise<void> | undefined;
let sessionFilter = "all";
let eventFilter = "all";
let gridExpanded = false;
let gridMonitors: Set<number> | undefined;
let fpsValue: number | undefined;
let fpsError = "";
const playViews = [["catalog", "Catálogo", "catalog"], ["link", "Link ou ID", "link"], ["servers", "Servidores", "servers"], ["friends", "Amigos", "friends"], ["saved", "Histórico", "history"]] as const;
const sessionViews = [["windows", "Janelas", "sessions"], ["live", "Ao vivo", "live"], ["activity", "Atividade", "history"]] as const;
const settingsViews = [["appearance", "Aparência", "palette"], ["roblox", "Roblox", "roblox"], ["backups", "Dados e backup", "archive"], ["alerts", "Alertas", "bell"]] as const;
let playView: typeof playViews[number][0] = "catalog";
let compact = false;
let inspectedAccount: number | null | undefined;
const accountFilters = [["all", "Todas"], ["playing", "Em jogo"], ["closed", "Fechadas"]] as const;
let accountFilter: typeof accountFilters[number][0] = "all";
let presenceByAccount = new Map<number, AccountPresence>();
let presenceKey = "";
let nextPresence = 0;
let pendingPresence = false;
let sidebarMarkup = "";
let enlargedPreview: string | null = null;
let catalogQuery = "";
let catalogResults: Game[] = [];
let catalogStatus: "idle" | "loading" | "ready" | "failed" = "idle";
let catalogVersion = 0;
let catalogTimer = 0;
const gameDetails = new Map<number, Game>();
const nextGameLookup = new Map<number, number>();
const searchSession = typeof crypto.randomUUID === "function" ? crypto.randomUUID() : String(Date.now());
let sessionView: "windows" | "activity" = "windows";
let settingsView: typeof settingsViews[number][0] = "appearance";
const playDraft = {
  friendAccount: null as number | null, friendUsername: "", socialOpen: false,
  serverPlace: "", serverOrder: "best", serverSeats: "", serverPing: "",
};
let workspaceLoaded = false;
let workspaceTimer = 0;
let lastWorkspace = "";
let writes = Promise.resolve();

function workspace(): Workspace {
  return { tab, selected: [...selected], input: launchInput, job, target: selectedTarget, compact, catalogQuery, ...playDraft };
}

function saveWorkspace(immediate = false) {
  if (overlay || !workspaceLoaded || state?.recovery) return;
  clearTimeout(workspaceTimer);
  const draft = workspace();
  const key = JSON.stringify(draft);
  if (key === lastWorkspace) return;
  const write = () => {
    lastWorkspace = key;
    writes = writes.then(() => invoke<void>("save_workspace", { workspace: draft })).catch(() => {
      if (lastWorkspace === key) lastWorkspace = "";
    });
  };
  if (immediate) write();
  else workspaceTimer = window.setTimeout(write, 180);
}

function restoreWorkspace(saved?: Workspace) {
  if (saved) {
    if (tabs.includes(saved.tab as Tab) || saved.tab === "Ao vivo") tab = saved.tab as Tab;
    saved.selected.forEach(id => selected.add(id));
    launchInput = saved.input;
    job = saved.job;
    selectedTarget = saved.target;
    compact = !!saved.compact;
    catalogQuery = saved.catalogQuery ?? "";
    for (const key of Object.keys(playDraft) as (keyof typeof playDraft)[]) {
      Object.assign(playDraft, { [key]: saved[key] });
    }
    if (saved.socialOpen) playView = "friends";
    else if (!catalogQuery && (launchInput || selectedTarget)) playView = "link";
  }
  workspaceLoaded = true;
  lastWorkspace = JSON.stringify(workspace());
}

function esc(value: unknown): string {
  return String(value ?? "").replace(/[&<>"']/g, character => ({
    "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;", "'": "&#39;",
  }[character]!));
}

const check = (value: boolean) => value ? " checked" : "";
const chosen = (value: boolean) => value ? " selected" : "";
const unavailable = (value: boolean) => value ? " disabled" : "";
const statusLabel = (session?: Session) => session
  ? ({ opening: "Abrindo", frontpage: "Na tela inicial", playing: "Em jogo", hung: "Sem resposta", restarting: "Fechando", "close-failed": "Falha ao fechar" }[session.status] ?? "Aberta")
  : "Fechada";
const formatTime = (seconds: number) => seconds < 60 ? seconds + " s" : Math.floor(seconds / 60) + " min";
const sessionOf = (id: number) => state?.sessions.find(item => item.id === id);
const display = (account: Account) => state?.settings.hideNames ? "Conta " + ((state.accounts.indexOf(account) + 1) || "oculta")
  : account.alias || account.name;
const nameOf = (id: number) => {
  const account = state?.accounts.find(account => account.id === id);
  return account ? display(account) : "Conta";
};
const countLabel = (count: number, singular: string, plural: string) => count + " " + (count === 1 ? singular : plural);

function action(name: string, text: string, extra = "", css = "") {
  return '<button type="button" class="' + css + '" data-action="' + name + '" ' + extra + ">" + esc(text) + "</button>";
}

function alert(message: unknown, error = false) {
  const text = String(message);
  const modalFeedback = document.querySelector<HTMLElement>("dialog[open] .dialog-feedback");
  if (modalFeedback && error) {
    modalFeedback.textContent = text;
    modalFeedback.hidden = false;
    return;
  }
  const repeat = notice.classList.contains("show") && noticeMessage.textContent === text &&
    notice.classList.contains("error") === error;
  noticeRepeats = repeat ? noticeRepeats + 1 : 1;
  if (!repeat) noticeMessage.textContent = text;
  noticeCount.hidden = !repeat;
  noticeCount.textContent = repeat ? "×" + noticeRepeats : "";
  notice.classList.toggle("error", error);
  notice.classList.add("show");
  if (repeat && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
    noticeCount.getAnimations().forEach(animation => animation.cancel());
    noticeCount.animate([{ transform: "scale(.84)" }, { transform: "scale(1)" }],
      { duration: 180, easing: "ease-out" });
  }
  clearTimeout(noticeTimer);
  noticeTimer = window.setTimeout(() => { notice.classList.remove("show"); }, 7200);
}

function targetDescription(target: Target) {
  if (target.follow) return "Seguir jogador " + target.follow;
  return "Place " + target.place + (target.vip || target.accessCode ? " · VIP" : target.job ? " · servidor " + target.job : "");
}

function head(title: string, detail = "", controls = "") {
  const art = tab === "Ao vivo" ? "live" : tabGlyphs[tab];
  return '<div class="section-head"><div class="page-heading"><span class="page-symbol" aria-hidden="true">' + icon(art) +
    '</span><div><h1 tabindex="-1">' + title + '</h1>' + (detail ? '<p>' + detail + '</p>' : '') + '</div></div>' +
    (controls ? '<div class="row">' + controls + '</div>' : '') + '</div>';
}

function viewChoices(group: string, actionName: string, options: readonly (readonly [string, string, Icon?])[], active: string, style = "") {
  return '<div class="view-choices ' + style + '" role="group" aria-label="' + group + '">' + options.map(([key, label, glyph]) =>
    '<button type="button" data-action="' + actionName + '" data-view="' + key + '" aria-pressed="' + (key === active) + '">' +
    (glyph ? icon(glyph) : '') +
    '<span>' + esc(label) + '</span>' +
    '<span class="view-indicator" aria-hidden="true"></span></button>').join("") + '</div>';
}

function brand() {
  return '<div class="brand"><span class="brand-icon"><img src="/idlestrap.png" alt=""></span><strong>IdleStrap</strong></div>';
}

function updateSelection() {
  inspectedAccount = undefined;
  saveWorkspace();
  const count = app.querySelector<HTMLElement>("#account-selection");
  if (count) count.textContent = countLabel(selected.size, "selecionada", "selecionadas");
  app.querySelectorAll<HTMLInputElement>("[data-pick]").forEach(input => {
    input.checked = selected.has(Number(input.dataset.pick));
    input.closest("tr")?.classList.toggle("is-selected", input.checked);
  });
  app.querySelector<HTMLElement>(".selection-bar")?.classList.toggle("has-selection", selected.size > 0);
  app.querySelectorAll<HTMLButtonElement>('.selection-bar [data-action], [data-action="clear"]').forEach(button => {
    button.disabled = selected.size === 0;
  });
  const side = app.querySelector<HTMLElement>("#accounts-side");
  if (side) {
    const detail = displayedAccount(visibleAccounts());
    side.innerHTML = accountsSide(detail);
    syncAccountPhotos(side);
    syncGameDetails();
    app.querySelectorAll<HTMLButtonElement>('[data-action="account-detail"]').forEach(button => {
      button.closest("tr")?.classList.toggle("is-inspected", detail?.id === Number(button.dataset.id));
    });
  }
}

function accountPortrait(account: Account, size = 32) {
  return '<span class="account-photo' + (size > 32 ? ' portrait-large' : '') + '" aria-hidden="true">' + icon("accounts") +
    (state!.settings.hideNames ? "" : '<img data-account-photo="' + account.id + '" alt="" width="' + size + '" height="' + size + '" decoding="async" referrerpolicy="no-referrer" hidden>') + '</span>';
}

function accountDetail(account: Account) {
  const session = sessionOf(account.id);
  const queued = state!.queue.includes(account.id);
  const presence = accountPresence(account.id);
  const status = session ? statusLabel(session) : queued ? "Na fila" : presence?.label ?? prevented.get(account.id) ?? "Fechada";
  const id = 'data-id="' + account.id + '"';
  return '<section class="panel account-detail' + (inspectedAccount === undefined ? ' automatic' : '') +
    '" id="account-detail" aria-labelledby="account-detail-title" tabindex="-1"><div class="detail-head">' +
    accountPortrait(account, 56) + action("account-detail-close", "×", 'aria-label="Fechar detalhes da conta"', "quiet compact") +
    '</div><h2 id="account-detail-title">' + esc(display(account)) + '</h2><p>' +
    (account.main ? "Conta principal" : "Conta alternativa") + '</p><dl class="detail-facts">' +
    '<div><dt>Estado</dt><dd>' + esc(status) + '</dd></div>' +
    (presence?.place ? '<div data-game-place="' + presence.place + '"><dt>Jogo</dt><dd data-game-name>Place ' + presence.place + '</dd></div>' : '') +
    (session ? '<div><dt>Tempo da sessão</dt><dd data-session-time="' + account.id + '">' + formatTime(session.seconds) + '</dd></div>' : '') +
    '<div><dt>Anti-AFK</dt><dd>' + (account.afk ? "Permitido" : "Desativado") + '</dd></div></dl>' +
    '<div class="detail-actions">' + (session?.window
      ? action("focus", "Trazer janela à frente", id, "primary")
      : action("frontpage", "Frontpage", id + unavailable(!!session || queued), "primary")) +
    action("edit", "Editar conta", id) + action("verify", "Verificar sessão", id, "quiet") +
    action("optimize", "Otimizações", id, "quiet") + '</div></section>';
}

function accountPresence(id: number) {
  const session = sessionOf(id);
  const remote = presenceByAccount.get(id);
  if (session?.status === "playing") {
    return { label: "Em jogo", place: session.place || session.target?.place || 0, playing: true };
  }
  if (remote?.userPresenceType === 2) {
    return { label: "Em jogo", place: remote.rootPlaceId || remote.placeId || 0, playing: true };
  }
  if (remote?.userPresenceType === 3) return { label: "No Studio", place: 0, playing: false };
  if (remote?.userPresenceType === 1 || session?.status === "frontpage") {
    return { label: "Online", place: 0, playing: false };
  }
  return null;
}

function presencePanel() {
  const section = app.querySelector<HTMLElement>("#sidebar-presence");
  if (!section || !state) return;
  const online = state.accounts.flatMap(account => {
    const presence = accountPresence(account.id);
    return presence ? [{ account, presence }] : [];
  });
  const content = '<h2>Contas online <span>' + online.length + '</span></h2>' +
    (online.length ? '<ul>' + online.map(({ account, presence }) =>
      '<li><button type="button" data-action="presence-account" data-id="' + account.id + '" data-game-place="' + presence.place +
      '" aria-label="Ver detalhes de ' + esc(display(account)) + '">' + accountPortrait(account) +
      '<span class="presence-copy"><strong>' + esc(display(account)) + '</strong><small title="' + presence.label + '"' +
      (presence.place ? ' data-game-name' : '') + '>' + presence.label + '</small></span>' +
      '<span class="dot playing" aria-hidden="true"></span></button></li>').join("") + '</ul>' :
      '<p>Nenhuma conta online visível.</p>');
  if (content === sidebarMarkup && section.hasChildNodes()) return;
  const focusId = section.contains(document.activeElement) ? (document.activeElement as HTMLElement).dataset.id : undefined;
  const scroll = section.querySelector("ul")?.scrollTop ?? 0;
  sidebarMarkup = content;
  section.innerHTML = content;
  const list = section.querySelector("ul");
  if (list) list.scrollTop = scroll;
  if (focusId) section.querySelector<HTMLElement>('[data-id="' + focusId + '"]')?.focus({ preventScroll: true });
  syncAccountPhotos(section);
}

function pollPresence() {
  if (overlay || !state?.accounts.length || state.recovery || pendingPresence) return;
  const key = state.accounts.map(account => account.id).join(",");
  if (key === presenceKey && Date.now() < nextPresence) return;
  presenceKey = key;
  nextPresence = Date.now() + 30000;
  pendingPresence = true;
  void invoke<AccountPresence[]>("account_presence").then(rows => {
    const value = new Map(rows.map(row => [row.userId, row]));
    const changed = JSON.stringify([...value]) !== JSON.stringify([...presenceByAccount]);
    presenceByAccount = value;
    presencePanel();
    syncGameDetails();
    if (changed && tab === "Contas" && !document.querySelector("dialog[open]") &&
        !(document.activeElement instanceof HTMLInputElement) && !app.querySelector("#sidebar-presence")?.contains(document.activeElement)) render();
  }).catch(() => {}).finally(() => { pendingPresence = false; });
}

function visibleAccounts() {
  const query = search.toLowerCase();
  return state!.accounts.filter(account =>
    (display(account).toLowerCase().includes(query) || (!state!.settings.hideNames && account.name.toLowerCase().includes(query))) &&
    (accountFilter === "all" || (accountFilter === "playing" && accountPresence(account.id)?.playing) ||
      (accountFilter === "closed" && !sessionOf(account.id) && !state!.queue.includes(account.id))));
}

function displayedAccount(accounts: Account[]) {
  if (inspectedAccount === undefined && selected.size <= 1 && !compact) {
    return accounts.find(account => selected.has(account.id)) ?? accounts[0];
  }
  return accounts.find(account => account.id === inspectedAccount);
}

function accountsSide(detail: Account | undefined) {
  if (detail) return accountDetail(detail);
  if (selected.size < 2) return "";
  return '<section class="panel account-detail group-detail"><h2>' + countLabel(selected.size, "conta selecionada", "contas selecionadas") +
    '</h2><ul>' + [...selected].slice(0, 4).map(id => '<li>' + esc(nameOf(id)) + '</li>').join("") +
    (selected.size > 4 ? '<li>+' + (selected.size - 4) + ' contas</li>' : '') +
    '</ul><div class="detail-actions">' + action("go-play", "Jogar com a seleção", "", "primary") +
    action("clear", "Limpar grupo", "", "quiet") + '</div></section>';
}

function showAccounts() {
  const total = state!.accounts.length;
  const inGame = state!.accounts.filter(account => accountPresence(account.id)?.playing).length;
  const queued = state!.queue.length;
  const accounts = visibleAccounts();
  const detail = displayedAccount(accounts);
  const list = accounts.map(account => {
    const session = sessionOf(account.id);
    const pending = !session && state!.queue.includes(account.id);
    const presence = accountPresence(account.id);
    const status = session ? statusLabel(session) : pending ? "Na fila" : presence?.label ?? prevented.get(account.id) ?? "Fechada";
    return '<tr class="' + (selected.has(account.id) ? 'is-selected ' : '') + (detail?.id === account.id ? 'is-inspected' : '') +
      '"><td><input type="checkbox" data-pick="' + account.id + '" aria-label="Selecionar ' + esc(display(account)) + '"' +
      check(selected.has(account.id)) + '></td><td class="account-cell"><button type="button" class="account-identity quiet" data-action="account-detail" data-id="' +
      account.id + '" aria-expanded="' + (detail?.id === account.id && inspectedAccount !== undefined) +
      '" aria-label="Detalhes de ' + esc(display(account)) + '">' + accountPortrait(account) + '<span><strong>' + esc(display(account)) + '</strong>' +
      (!state!.settings.hideNames && account.alias ? '<small>@' + esc(account.name) + '</small>' : '') +
      '</span></button></td><td class="account-kind">' + (account.main ? "Principal" : "Alternativa") + '</td><td><span class="status-chip ' +
      esc(session?.status ?? (pending ? "opening" : presence?.playing ? "playing" : presence ? "online" : "")) + '"><span class="dot"></span>' + esc(status) + '</span></td><td class="tools"><div class="account-row-actions">' +
      '<button type="button" class="compact frontpage-button" data-action="frontpage" data-id="' + account.id +
      '" title="Abrir a tela inicial do Roblox com esta conta" aria-label="Abrir Frontpage de ' + esc(display(account)) + '"' +
      unavailable(!!session || pending) + '>' + icon("roblox") + '<span>Frontpage</span></button>' +
      action("account-options", "···", 'data-id="' + account.id + '" aria-label="Mais ações de ' + esc(display(account)) + '" title="Mais ações"', "quiet compact account-more") + '</div></td></tr>';
  }).join("");
  const multi = state!.multi_active ?? state!.settings.multi;
  const toolbar = '<div class="row account-tools" role="group" aria-label="Controles do Roblox">' +
    '<button type="button" data-action="multi" aria-pressed="' + multi + '"><span class="dot' +
    (multi ? ' playing' : '') + '" aria-hidden="true"></span>Multi Conta</button>' +
    (state!.settings.multi && !multi ? '<small class="multi-pending">Ativação pendente</small>' +
      action("multi-disable", "Desativar", 'title="Desativar Multi Conta"', "quiet compact") : '') +
    '<button class="icon-tool" type="button" data-action="roblox-tools" aria-label="Mais controles do Roblox" title="Mais controles do Roblox">' + icon("settings") + '</button></div>';
  const header = head("Contas", "Selecione as contas para jogar ou abra a Frontpage pela lista.",
    toolbar + (total ? action("add", "Adicionar conta", "", "primary") : ""));
  if (!total) {
    return header + '<section class="panel empty empty-start"><span class="empty-symbol" aria-hidden="true">' + icon("accounts") + '</span>' +
      '<h2>Adicione sua primeira conta</h2><p>Depois, você pode escolher um jogo e acompanhar a sessão aqui.</p>' +
      action("add", "Adicionar conta", "", "primary") + '</section>';
  }
  return header + '<dl class="summary"><div><dt>Contas salvas</dt><dd>' + total + '</dd></div>' +
    '<div><dt>Em jogo</dt><dd class="live-count"><span class="dot playing"></span>' + inGame + '</dd></div>' +
    '<div><dt>Na fila</dt><dd>' + queued + '</dd></div></dl>' +
    '<div class="accounts-layout"><section class="panel account-panel"><div class="account-toolbar"><label class="search-field">' + icon("search") + '<input id="filter" placeholder="Buscar contas" aria-label="Buscar contas" value="' + esc(search) + '"></label>' +
    '<div class="account-filters">' + viewChoices("Filtrar contas", "account-filter", accountFilters, accountFilter) + '</div><div class="row account-selection-tools">' +
    action("select-all", "Selecionar visíveis", unavailable(!accounts.length), "quiet compact") + action("clear", "Limpar seleção", unavailable(!selected.size), "quiet compact") + '</div></div>' +
    (list ? '<div class="table-wrap"><table aria-label="Contas salvas"><thead><tr><th scope="col"><span class="sr-only">Selecionar</span></th><th scope="col">Conta</th><th scope="col">Tipo</th><th scope="col">Estado</th><th scope="col">Ações</th></tr></thead><tbody>' +
     list + '</tbody></table></div>' : '<div class="empty">Nenhuma conta corresponde à busca.</div>') +
    '<div class="selection-bar' + (selected.size ? ' has-selection' : '') + '"><span id="account-selection" role="status">' + countLabel(selected.size, "selecionada", "selecionadas") + '</span><div class="row">' +
    action("remove", "Remover", unavailable(!selected.size), "quiet danger") + action("go-play", "Escolher jogo", unavailable(!selected.size), "primary") +
    '</div></div></section><div id="accounts-side">' + accountsSide(detail) + '</div></div>';
}

function showPlay() {
  const launchPresets = state!.presets ?? [];
  const games = (items: { label: string; target: Target }[], kind: "favorite" | "recent") =>
    items.length ? '<ul class="items game-history">' + items.map((item, i) => '<li><div class="history-game" data-game-place="' + item.target.place + '">' +
      gameArt(null, true) + '<div><strong' + (kind === "recent" ? ' data-game-name' : '') + '>' + esc(item.label) +
      '</strong>' + (kind === "favorite" ? '<small data-game-name>' + esc(targetDescription(item.target)) + '</small>' : '<small>' + esc(targetDescription(item.target)) + '</small>') +
      '</div></div><div class="row">' +
      action("pick-target", "Usar", 'data-index="' + i + '" data-kind="' + kind + '"') +
      (kind === "favorite" ? action("remove-favorite", "Remover", 'data-index="' + i + '"') : '') + '</div></li>').join("") + '</ul>' :
      '<p class="muted">Nenhum destino salvo.</p>';
  const link = '<label>Link do Roblox ou Place ID<input id="destination" name="input" form="launch-form" value="' + esc(launchInput) +
    '" placeholder="Ex. 920587237 ou link VIP"></label><details class="options"' + (job ? ' open' : '') +
    '><summary>Servidor específico</summary><label>Job ID<input id="job" name="job" form="launch-form" value="' + esc(job) + '" placeholder="ID da instância"></label></details>';
  const social = '<form id="follow-form" class="inline-form"><label>Seguir pelo nome<input name="username" required placeholder="Nome de usuário" value="' + esc(playDraft.friendUsername) + '"></label><button>Usar jogador</button></form>' +
    '<form id="friends-form" class="inline-form"><label>Amigos online<select name="id" aria-label="Amigos online" required><option value="">Escolha uma conta</option>' +
    state!.accounts.map(account => '<option value="' + account.id + '"' + chosen(playDraft.friendAccount === account.id) + '>' + esc(display(account)) + '</option>').join("") +
    '</select></label><button>Buscar amigos</button></form>' +
    (friends.length ? '<ul class="items">' + friends.map(([user, presence], i) => '<li><div><strong>' + esc(user.name) +
      '</strong><small>' + esc(state!.settings.hideNames ? (presence.userPresenceType === 2 ? "Em jogo" : "Online") : presence.lastLocation || "Online") +
      '</small></div>' + action("follow-friend", "Seguir", 'data-index="' + i + '"') + '</li>').join("") + '</ul>' : '');
  const servers = '<form id="servers-form"><label>Place ID do jogo<input name="place" type="number" min="1" value="' +
    esc(playDraft.serverPlace || (/^\d+$/.test(launchInput) ? launchInput : selectedTarget?.place || serverPlace || "")) + '" required></label><div class="inline-form"><label>Vagas<input name="seats" type="number" min="1" max="1000" value="' +
    esc(playDraft.serverSeats || Math.max(1, selected.size)) + '"></label><label>Ping máximo<input name="ping" type="number" min="1" placeholder="Opcional" value="' + esc(playDraft.serverPing) + '"></label></div>' +
    '<label>Ordenação<select name="order" aria-label="Ordenação">' +
    [["best", "Melhor encaixe"], ["full", "Mais cheio"], ["empty", "Mais vazio"], ["random", "Aleatório"]].map(([value, label]) =>
      '<option value="' + value + '"' + chosen(playDraft.serverOrder === value) + '>' + label + '</option>').join("") + '</select></label>' +
    '<button>Buscar servidores</button></form>' +
    (found.length ? '<ul class="items">' + found.map((server, i) => '<li><div><strong>' + server.playing + "/" + server.maxPlayers +
      ' jogadores</strong><small>' + esc(server.id) + (server.ping == null ? "" : " · " + server.ping + " ms") +
    '</small></div>' + action("server", "Usar", 'data-index="' + i + '"') + '</li>').join("") + '</ul>' : '');
  const saved = '<section><h3>Favoritos</h3>' + games(state!.favorites, "favorite") +
    '</section><section><h3>Histórico recente</h3>' + games(state!.recent.map(target => ({ label: targetDescription(target), target })), "recent") +
    '</section><section><h3>Perfis de lançamento</h3>' +
    (launchPresets.length ? '<ul class="items">' + launchPresets.map((preset, index) => '<li><div><strong>' + esc(preset.label) +
      '</strong><small>' + esc(targetDescription(preset.target)) + ' · ' + countLabel(preset.accounts.length, "conta", "contas") + '</small></div><div class="row">' +
      action("load-preset", "Carregar", 'data-index="' + index + '"') + action("remove-preset", "Remover", 'data-index="' + index + '"', "quiet") + '</div></li>').join("") + '</ul>' :
      '<p class="muted">Nenhum perfil salvo.</p>') + '</section>';
  const recent = state!.recent.slice(0, 3);
  const resume = recent.length ? '<section class="continue-section"><h3>Continuar jogando</h3><div class="continue-grid">' +
    recent.map((target, index) => '<button type="button" class="continue-game" data-game-place="' + target.place +
      '" data-action="pick-target" data-kind="recent" data-index="' + index + '">' + gameArt(null, true) +
      '<strong data-game-name>' + esc(targetDescription(target)) + '</strong></button>').join("") + '</div></section>' : '';
  const catalog = '<form id="catalog-form" class="catalog-search"><label for="catalog-query">Buscar pelo nome do jogo</label>' +
    '<div class="catalog-search-row"><label class="search-field">' + icon("search") +
    '<input type="search" id="catalog-query" name="catalog-query" aria-label="Buscar pelo nome do jogo" placeholder="Ex. Brookhaven" maxlength="100" value="' + esc(catalogQuery) +
    '"></label><button>Buscar</button></div></form><div id="catalog-continue"' + (catalogQuery.trim() ? ' hidden' : '') +
    '>' + resume + '</div><div id="catalog-results">' + catalogMarkup() + '</div>';
  return head("Jogar", "Escolha o destino e confira quem vai entrar.") +
    '<section class="panel pad destination-panel"><h2 class="sr-only">Escolher destino</h2>' +
    viewChoices("Como escolher o destino", "play-view", playViews, playView, "top-tabs play-tabs") +
    '<div class="view-content">' + { catalog, link, servers, friends: social, saved }[playView] + '</div></section>' +
    '<section class="launch-dock" aria-label="Lançamento"><form id="launch-form"><div class="launch-selection"><div id="launch-art" aria-hidden="true">' +
    gameArt(null) + '</div><div class="launch-copy"><strong>Destino</strong><p id="launch-destination" aria-live="polite">' + esc(currentDestination()) +
    '</p></div></div><div class="launch-controls">' +
    action("go-accounts", selected.size ? countLabel(selected.size, "conta", "contas") : "Escolher contas", 'title="Escolher contas para entrar"', "compact") +
    '<details class="launch-menu"><summary title="Opções de lançamento" aria-label="Opções de lançamento">···</summary><div class="launch-save">' +
    action("favorite", "Salvar favorito", unavailable(!hasDestination()), "quiet compact") +
    action("save-preset", "Salvar perfil", unavailable(!selected.size || !hasDestination()), "quiet compact") + '</div></details>' +
    '<button id="launch-submit" class="primary"' + unavailable(!selected.size || !hasDestination()) + '>Entrar no jogo</button></div></form></section>';
}

const hasDestination = () => !!(selectedTarget || launchInput.trim());
function currentDestination() {
  const name = selectedTarget && gameDetails.get(selectedTarget.place)?.name;
  if (selectedTarget) return (name ? name + " · " : "") + targetDescription(selectedTarget);
  return launchInput.trim() + (launchInput.trim() && job.trim() ? " · servidor " + job.trim() : "") || "Escolha um jogo ou servidor.";
}

function updateLaunchReview() {
  const label = document.querySelector<HTMLElement>("#launch-destination");
  if (label) {
    label.textContent = currentDestination();
    label.title = currentDestination();
  }
  const art = document.querySelector<HTMLElement>("#launch-art");
  const game = selectedTarget && gameDetails.get(selectedTarget.place);
  if (art && art.dataset.place !== String(game ? selectedTarget!.place : 0)) {
    art.dataset.place = String(game ? selectedTarget!.place : 0);
    art.innerHTML = gameArt(game?.image ?? null);
  }
  const submit = document.querySelector<HTMLButtonElement>("#launch-submit");
  if (submit) submit.disabled = !selected.size || !hasDestination();
  const favorite = document.querySelector<HTMLButtonElement>(".launch-save [data-action=favorite]");
  if (favorite) favorite.disabled = !hasDestination();
  const preset = document.querySelector<HTMLButtonElement>(".launch-save [data-action=save-preset]");
  if (preset) preset.disabled = !selected.size || !hasDestination();
}

function gameArt(image: string | null, history = false) {
  return '<span class="game-art" aria-hidden="true">' + icon("roblox") +
    '<img alt="" loading="lazy" decoding="async" referrerpolicy="no-referrer"' +
    (history ? ' data-game-image' : '') + (image ? ' src="' + esc(image) + '"' : ' hidden') + '></span>';
}

function catalogMarkup() {
  if (catalogStatus === "failed") return '<p role="status">A busca do Roblox está indisponível. Você pode tentar de novo ou usar Link ou ID.</p>';
  if (catalogStatus === "loading" || catalogStatus === "idle") return '<p role="status">Buscando jogos…</p>';
  if (!catalogResults.length) return '<p role="status">Nenhum jogo encontrado para essa busca.</p>';
  return '<h3>' + (catalogQuery.trim() ? "Resultados" : "Jogos para explorar") + '</h3><div class="catalog-grid">' +
    catalogResults.map((game, index) => '<button type="button" class="catalog-card" data-action="pick-game" data-index="' + index +
      '" aria-pressed="' + (selectedTarget?.place === game.rootPlaceId) + '">' + gameArt(game.image) +
    '<span class="catalog-copy"><strong title="' + esc(game.name) + '">' + esc(game.name) + '</strong><small>' + esc(game.creator.name) + '</small>' +
      '<span class="catalog-players"><span class="dot playing"></span>' + game.playing.toLocaleString("pt-BR") + ' jogando</span>' +
      '<small>Place ID ' + game.rootPlaceId + '</small></span></button>').join("") + '</div>';
}

function searchCatalog(delay = 320) {
  const version = ++catalogVersion;
  const query = catalogQuery.trim();
  clearTimeout(catalogTimer);
  catalogStatus = "loading";
  const paint = () => {
    const results = document.querySelector("#catalog-results");
    if (results) results.innerHTML = catalogMarkup();
    const recent = document.querySelector<HTMLElement>("#catalog-continue");
    if (recent) recent.hidden = query.length > 0;
  };
  paint();
  catalogTimer = window.setTimeout(async () => {
    try {
      const games = await invoke<Game[]>("game_catalog", { query, sessionId: searchSession });
      if (version !== catalogVersion) return;
      catalogResults = games;
      games.forEach(game => gameDetails.set(game.rootPlaceId, game));
      catalogStatus = "ready";
    } catch {
      if (version !== catalogVersion) return;
      catalogStatus = "failed";
    }
    paint();
    updateLaunchReview();
  }, delay);
}

function syncGameDetails() {
  const rows = Array.from(app.querySelectorAll<HTMLElement>("[data-game-place]"));
  const paint = () => {
    for (const row of rows) {
      const game = gameDetails.get(Number(row.dataset.gamePlace));
      if (!game) continue;
      const name = row.querySelector("[data-game-name]");
      const image = row.querySelector<HTMLImageElement>("[data-game-image]");
      if (name) {
        name.textContent = game.name;
        name.setAttribute("title", game.name);
      }
      if (image && game.image) { image.src = game.image; image.hidden = false; }
    }
    updateLaunchReview();
  };
  const now = Date.now();
  const places = [...new Set([selectedTarget?.place ?? 0, ...rows.map(row => Number(row.dataset.gamePlace))])]
    .filter(place => place > 0 && !gameDetails.has(place) && (nextGameLookup.get(place) ?? 0) <= now)
    .slice(0, 32);
  paint();
  if (!places.length) return;
  places.forEach(place => nextGameLookup.set(place, now + 60000));
  void invoke<Record<string, Game>>("game_details", { places }).then(games => {
    for (const [place, game] of Object.entries(games)) gameDetails.set(Number(place), game);
    if (!overlay && state) syncGameDetails();
  }).catch(() => {});
}
function showSessions() {
  const sessions = state!.sessions.filter(session => sessionFilter === "all" || session.status === sessionFilter).map(session => '<li><div><strong>' + esc(nameOf(session.id)) + '</strong><small>' +
    esc(statusLabel(session)) + " · PID " + session.pid + " · " + formatTime(session.seconds) + '</small></div><div class="row">' +
    action("focus", "Mostrar janela", 'data-id="' + session.id + '"' + unavailable(!session.window)) +
    action("close", "Fechar", 'data-id="' + session.id + '"' + unavailable(!session.window)) + '</div></li>').join("");
  const queue = state!.queue.map(id => '<li><span>' + esc(nameOf(id)) + '</span></li>').join("");
  const groups: Record<string, string[]> = { alerts: ["error", "drop", "watcher"], launches: ["launch", "queue", "session"], automation: ["rejoin", "afk"], dev: ["dev", "watcher"] };
  const eventNames: Record<string, string> = { error: "Erro", drop: "Queda", watcher: "Monitoramento", launch: "Abertura", queue: "Fila", session: "Sessão", rejoin: "Reconexão", afk: "Anti-AFK", dev: "Diagnóstico" };
  const events = state!.events.filter(event => eventFilter === "all" || groups[eventFilter]?.includes(event.kind)).map(event => '<li><time>' + new Date(event.time * 1000).toLocaleTimeString("pt-BR") +
    '</time><strong class="' + (["error", "drop"].includes(event.kind) ? "event-alert" : "") + '">' + esc(eventNames[event.kind] ?? event.kind) +
    '</strong><span>' + esc(state!.settings.hideNames ? event.message.replace(/(Conta|conta) \d+/g, "$1 oculta") : event.message) + '</span></li>').join("");
  const checkpoint = state!.checkpoint;
  const summary = checkpoint && !state!.sessions.length && !state!.queue.length
    ? '<p class="checkpoint" role="status">Ao sair do IdleStrap: ' +
      [checkpoint.pending ? checkpoint.pending + " na fila" : "", checkpoint.opening ? checkpoint.opening + " abrindo" : "",
        checkpoint.playing ? checkpoint.playing + " em jogo" : "", checkpoint.other ? checkpoint.other + " em outra etapa" : ""]
        .filter(Boolean).join(" · ") + '</p>' : "";
  const activity = '<section class="panel pad activity view-content">' +
    filterHeading("Atividade", "event-filter", "Filtrar atividade", eventFilter, [["all", "Tudo"], ["alerts", "Alertas e quedas"], ["launches", "Fila e sessões"], ["automation", "Automação"], ["dev", "Dev Only"]]) +
    (events ? '<ul class="events">' + events + '</ul>' : '<p class="muted">' + (eventFilter === "all" ? "Nenhuma atividade registrada." : "Nenhuma atividade nesse filtro.") + '</p>') + '</section>';
  const queuePanel = (queue || state!.can_cancel) ? '<section class="panel pad"><h2>Fila de lançamento</h2>' +
    (queue ? '<ul class="items">' + queue + '</ul>' : '<p class="muted">Há uma reconexão agendada.</p>') +
    action("cancel", "Cancelar fila") + '</section>' : '';
  return sessionsHeader("Acompanhe as janelas, a fila e as quedas.", sessionView) +
    (sessionView === "activity" ? activity : summary + '<div class="sessions-layout view-content"><section class="panel pad">' +
    filterHeading("Janelas abertas", "session-filter", "Filtrar janelas", sessionFilter, [["all", "Todas"], ["playing", "Em jogo"], ["frontpage", "Na tela inicial"], ["opening", "Abrindo"], ["hung", "Sem resposta"], ["restarting", "Fechando"], ["close-failed", "Falha ao fechar"]]) +
    (sessions ? '<ul class="items">' + sessions + '</ul>' : '<p class="muted">' + (sessionFilter === "all" ? "Nenhuma janela rastreada." : "Nenhuma janela nesse estado.") + '</p>') +
    (!state!.sessions.some(session => session.window) ? '' : '<details class="options session-grid-options"' + (gridExpanded ? ' open' : '') + '><summary>Organizar janelas em grade</summary>' +
    '<form id="grid-form"><fieldset><legend>Monitores</legend><div class="choices">' +
    devices.monitors.map(monitor => '<label><input type="checkbox" name="monitors" value="' + monitor.id +
      '"' + check(gridMonitors?.has(monitor.id) ?? true) + '> Tela ' + (monitor.id + 1) + ' · ' + monitor.width + ' × ' + monitor.height + '</label>').join("") +
    '</div></fieldset><button>Organizar janelas</button></form></details>') + '</section>' + queuePanel + '</div>');
}

function sessionsHeader(detail: string, view: string, tools = "") {
  return head("Sessões", detail, tools + action("overlay", "Painel flutuante", "", "quiet")) +
    viewChoices("Visualização das sessões", "session-view", sessionViews, view, "top-tabs session-tabs");
}

function filterHeading(title: string, id: string, label: string, current: string, values: [string, string][]) {
  return '<div class="filter-heading"><h2>' + title + '</h2><select id="' + id + '" aria-label="' + label + '">' +
    values.map(([value, text]) => '<option value="' + value + '"' + chosen(current === value) + '>' + text + '</option>').join("") +
    '</select></div>';
}

function showLive() {
  const drops = new Map<number, string>();
  const now = Date.now() / 1000;
  for (const event of state!.events) {
    if (event.kind !== "drop" || now - event.time > 600) continue;
    const match = /^Conta (\d+) · (.+)/u.exec(event.message);
    if (!match) continue;
    const id = Number(match[1]);
    const session = sessionOf(id);
    if (session?.status === "playing" && now - session.seconds > event.time + 2) continue;
    if (state!.accounts.some(account => account.id === id) && !drops.has(id)) drops.set(id, match[2]);
  }
  const cards = previews.map((entry, index) => {
      const session = state!.sessions.find(session => session.pid === entry[0]);
      const name = session ? nameOf(session.id) : "Roblox · janela " + (index + 1);
      const key = previewKey(entry);
      const frame = previewFrames.get(key);
      const drop = session && drops.get(session.id);
      if (session) drops.delete(session.id);
      const account = session && state!.accounts.find(account => account.id === session.id);
      return { key, markup: '<section class="panel feed"><div class="feed-head"><div class="feed-identity">' +
        (account ? accountPortrait(account) : icon("roblox")) + '<div><strong>' + esc(name) + '</strong><small>' +
        (session ? esc(statusLabel(session)) : "Aberta fora do IdleStrap") + '</small></div></div>' +
        (session ? action("focus", "Trazer à frente", 'data-id="' + session.id + '"', "compact") : '') + '</div>' +
        '<button type="button" class="feed-image" data-action="expand-preview" data-preview="' + key + '" aria-pressed="' +
        (key === enlargedPreview) + '" aria-label="' + esc((key === enlargedPreview ? "Reduzir prévia de " : "Ampliar prévia de ") + name) +
        '"><img data-feed="' + key + '" alt="' + esc("Prévia de " + name) + '"' +
        (frame ? ' src="' + esc(frame) + '"' : ' hidden') + '><span data-feed-message="' + key + '"' +
        (frame ? ' hidden' : '') + '>' + (live ? "Aguardando captura…" : "Prévia pausada.") + '</span></button>' +
        (drop ? '<p class="feed-drop">' + esc(drop) + '</p>' : '') + '</section>' };
    });
  const featured = cards.find(card => card.key === enlargedPreview);
  const others = cards.filter(card => card !== featured).map(card => card.markup).join("");
  const alerts = drops.size ? '<section class="live-drops" aria-label="Quedas recentes">' + [...drops].map(([id, reason]) =>
    '<div class="panel feed-drop"><strong>' + esc(nameOf(id)) + '</strong><span>' + esc(reason) + '</span></div>').join("") + '</section>' : '';
  return sessionsHeader("Clique numa prévia para ver a janela em tamanho maior.", "live",
    previews.length ? action("live", live ? "Pausar prévias" : "Retomar prévias", "", "primary") : "") +
    (featured ? '<div class="live-focus">' + featured.markup + (others ? '<div class="live-secondary">' + others + '</div>' : '') + '</div>' :
    cards.length ? '<div class="live-grid view-content">' + others + '</div>' :
      '<section class="panel empty empty-start view-content"><span class="empty-symbol" aria-hidden="true">' + icon("live") + '</span>' +
      '<h2>Nenhuma janela ao vivo</h2><p>Quando você abrir o Roblox, a prévia aparecerá aqui automaticamente.</p></section>') + alerts;
}

function toggle(name: keyof Settings, label: string, value: boolean) {
  return '<label class="setting-check"><input type="checkbox" name="' + name + '"' + check(value) + '> <span>' + label + '</span></label>';
}

function showAutomation() {
  return head("Automação", "Configure o que roda em segundo plano.") +
    automationForm(automationDraft ?? initialAutomation(state!.settings), state!.accounts.filter(account => account.afk).length, !!automationDraft);
}

function settingsHeading(symbol: Icon, title: string, description: string) {
  return '<div class="settings-card-heading"><span class="settings-card-icon" aria-hidden="true">' + icon(symbol) +
    '</span><div><h2>' + title + '</h2><p>' + description + '</p></div></div>';
}

function settingsAction(symbol: Icon, title: string, description: string, controls: string) {
  return '<section class="panel pad setting-action">' + settingsHeading(symbol, title, description) +
    '<div class="row settings-actions">' + controls + '</div></section>';
}

function settingsContent() {
  const s = state!.settings;
  const missingVersion = s.version && !devices.versions.some(version => version.path === s.version);
  const roblox = robloxSettingsLoad ? '<section class="panel pad" role="status">Carregando as opções do Roblox…</section>' :
    '<form id="settings-form" class="panel pad settings-form">' +
    settingsHeading("roblox", "Cliente Roblox", "Escolha a instalação e como identificar as janelas.") +
    '<div class="settings-fields"><label>Versão<select name="version" aria-label="Versão"><option value="">Mais recente detectada</option>' +
    (missingVersion ? '<option value="' + esc(s.version) + '" selected>Versão salva, indisponível agora</option>' : '') +
    devices.versions.map(version => '<option value="' + esc(version.path) + '"' + chosen(version.path === s.version) + '>' +
      esc(version.source + " · " + version.name) + '</option>').join("") +
    '</select></label><label>Prioridade<select name="priority" aria-label="Prioridade">' +
    [["normal", "Normal"], ["below", "Abaixo do normal"], ["idle", "Baixa"]].map(([value, label]) =>
      '<option value="' + value + '"' + chosen(value === s.priority) + '>' + label + '</option>').join("") +
    '</select></label></div><div class="settings-toggles">' +
    toggle("renameWindows", "Nomear janelas pela conta", s.renameWindows) + toggle("hideNames", "Ocultar nomes de contas", s.hideNames) +
    '</div><div class="row settings-footer"><button class="primary">Salvar configurações</button></div></form>' + fpsForm() +
    settingsAction("automation", "Potato Mode", "Reduz os gráficos da instalação selecionada.", action("potato-mode", "Configurar", 'aria-label="Potato Mode"'));
  const backups = settingsAction("sessions", "Cofre e backups", "Os backups são protegidos pelo seu usuário do Windows.",
    action("backup", "Criar backup") + action("open-data", "Abrir pasta de dados")) +
    '<section class="panel pad settings-form">' + settingsHeading("history", "Restaurar cópia", "Carregue um arquivo de backup do IdleStrap.") +
    restoreForm() + '</section>';
  const layout = settingsAction("live", "Modo de exibição", "Ajuste o espaçamento das listas.",
    viewChoices("Modo de exibição", "density", [["comfortable", "Confortável"], ["compact", "Compacto"]], compact ? "compact" : "comfortable"));
  const video = settingsAction("live", "Modo de vídeo seguro", "Segure Shift ao abrir o IdleStrap para desativar a aceleração da interface.", "");
  return { appearance: layout + appearanceForm() + video, roblox, backups, alerts: webhookForm() }[settingsView];
}

function showSettings() {
  return head("Configurações") + viewChoices("Categorias de configurações", "settings-view", settingsViews, settingsView, "top-tabs settings-navigation") +
    '<div class="view-content settings-category">' + settingsContent() + '</div>' +
    '<div class="settings-release-footer">' + action("check-updates", "Buscar atualizações", 'aria-haspopup="dialog"', "quiet settings-release-link") +
    '<button type="button" class="quiet settings-release-link" data-action="release-notes" aria-haspopup="dialog">' +
    icon("history") + ' <span>Novidades</span><small>v' + esc(releaseNotes[0].version) + '</small></button></div>';
}

function showReleaseNotes() {
  const notes = releaseNotes.slice(0, 5).map(({ version, changes }) =>
    '<li><h3>v' + esc(version) + '</h3><ul>' + changes.map(({ kind, text }) =>
      '<li><strong>' + esc(kind) + '</strong> ' + esc(text) + '</li>').join("") + '</ul></li>').join("");
  dialog("Histórico de atualizações", '<ol class="release-notes">' + notes + '</ol>', "release-notes-form", "");
}

function paintRobloxSettings() {
  if (tab !== "Configurações" || settingsView !== "roblox") return;
  const panel = app.querySelector(".settings-category");
  if (panel) panel.innerHTML = settingsContent();
}

async function loadFps() {
  try {
    fpsValue = await invoke<number>("read_fps");
    fpsError = "";
  } catch (error) {
    fpsValue = undefined;
    fpsError = String(error);
  }
}

function loadRobloxSettings() {
  robloxSettingsLoad ??= Promise.all([
    invoke<Devices>("devices").then(next => { devices = next; }).catch(() => {}),
    loadFps(),
  ]).then(() => {}).finally(() => { robloxSettingsLoad = undefined; });
  return robloxSettingsLoad;
}

function fpsForm() {
  const options: [number, string][] = [[-1, "Padrão do Roblox (60 FPS)"], [60, "60 FPS"], [120, "120 FPS"], [144, "144 FPS"], [240, "240 FPS"]];
  const current = typeof fpsValue === "number" ? fpsValue : undefined;
  const hasMain = state!.accounts.some(account => account.main);
  return '<form id="fps-form" class="panel pad settings-form">' +
    settingsHeading("play", "Limite de FPS do Roblox", "Limite global do usuário do Windows. Feche o Roblox para aplicar.") +
    '<div class="settings-fields fps-fields"><label>FPS máximo<select name="fps" aria-label="FPS máximo" required>' +
    (options.some(([value]) => value === current) ? '' :
      '<option value="" selected disabled>' + (current === undefined ? "Escolha um limite" : esc(current) + " FPS (atual)") + '</option>') +
    options.map(([value, label]) => '<option value="' + value + '"' + chosen(current === value) + '>' + label + '</option>').join("") + '</select></label>' +
    (hasMain ? '<label class="setting-check"><input type="checkbox" name="includeMain" required><span>Aplicar também à conta Principal</span></label>' : '') + '</div>' +
    (fpsError ? '<p class="muted">' + esc(fpsError) + '</p>' : '') +
    '<div class="row settings-footer">' + action("reload-fps", "Recarregar", "", "quiet") + '<button class="primary">Aplicar limite</button></div></form>';
}

function webhookForm() {
  const config = state?.webhook;
  return '<form id="webhook-form" class="panel pad settings-form">' +
    settingsHeading("bell", "Alertas no Discord", "Envia a conta, o motivo da queda e o Place ID para o canal do webhook.") +
    '<label>Link do webhook<input type="password" name="url" autocomplete="off" spellcheck="false" maxlength="300" placeholder="' +
    (config?.configured ? "Link salvo. Preencha para trocar." : "https://discord.com/api/webhooks/…") + '"></label>' +
    '<label class="setting-check"><input type="checkbox" name="enabled"' + check(!!config?.enabled) + '> Avisar se o Roblox fechar com erro ou perder a conexão</label>' +
    '<label class="setting-check"><input type="checkbox" name="screenshot"' + check(!!config?.screenshot) + '> Anexar a última captura do jogo, quando disponível</label>' +
    '<div class="row settings-footer">' +
    action("webhook-test", "Enviar teste", unavailable(!config?.configured)) +
    (config?.configured ? action("webhook-remove", "Remover link", "", "quiet danger") : "") +
    '<button class="primary">Salvar webhook</button></div></form>';
}

function restoreForm() {
  return '<form id="restore-form"><label>Arquivo de backup<input name="filename" required placeholder="C:\\…\\idlestrap-….dpapi"></label><button>Restaurar backup</button></form>';
}

function showRecovery(error: string) {
  app.innerHTML = '<main class="recovery">' + brand() +
    head("Recuperar cofre") + '<section class="panel pad"><p role="status">' + esc(error) + '</p>' +
    '<p>Restaure um backup feito neste usuário do Windows. Durante a restauração, uma cópia do cofre atual será salva na pasta de dados.</p>' +
    restoreForm() + '<hr>' + action("open-data", "Abrir pasta de dados") + '</section></main><dialog id="dialog" aria-labelledby="dialog-title"></dialog>';
}

function showOverlay() {
  const sessions = state?.sessions ?? [];
  const drops = state?.events.filter(event => event.kind === "drop").slice(0, 3) ?? [];
  app.innerHTML = '<main class="overlay"><div class="section-head">' + brand() + '<span>' + countLabel(sessions.length, "sessão", "sessões") + '</span></div>' +
    '<button type="button" class="primary" data-action="overlay-afk"' + unavailable(!state) + '>Anti-AFK ' + (state?.settings.afk ? "ligado" : "desligado") +
    '</button><h2>Contas</h2><ul class="items">' + sessions.map(session => '<li><strong>' + esc(nameOf(session.id)) +
    '</strong><span>' + esc(statusLabel(session)) + '</span></li>').join("") + '</ul><h2>Quedas recentes</h2>' +
    (drops.length ? '<ul class="items">' + drops.map(event => '<li>' + esc(state?.settings.hideNames ? event.message.replace(/(Conta|conta) \d+/g, "$1 oculta") : event.message) + '</li>').join("") +
      '</ul>' : '<p class="muted">Nenhuma queda registrada.</p>') + '</main>';
}

const savedAppearance = () => state?.appearance ?? defaultAppearance;
const visibleAppearance = () => tab === "Configurações" && settingsView === "appearance" && !state?.recovery
  ? appearanceDraft ?? savedAppearance() : savedAppearance();

function render() {
  const appearance = visibleAppearance();
  applyAppearance(appearance);
  if (state?.recovery) {
    renderedTab = undefined;
    if (overlay) app.innerHTML = '<main class="overlay"><p>Recupere o cofre na janela principal.</p></main>';
    else showRecovery(state.recovery);
    return;
  }
  if (overlay) { showOverlay(); return; }
  document.body.dataset.density = compact ? "compact" : "comfortable";
  document.body.dataset.page = tab === "Jogar" ? "play" : "";
  saveWorkspace();
  const pages = { Contas: showAccounts, Jogar: showPlay, Sessões: showSessions, "Ao vivo": showLive, "Automação": showAutomation, "Configurações": showSettings };
  const current = document.activeElement instanceof HTMLInputElement && document.activeElement.id === "filter";
  const caret = current ? (document.activeElement as HTMLInputElement).selectionStart : null;
  if (!app.querySelector("#workspace")) {
    app.innerHTML = '<div class="layout"><aside>' + brand() +
      '<nav aria-label="Seções">' + tabs.map(item => '<button type="button" class="nav-link" data-tab="' + item + '">' +
        icon(tabGlyphs[item]) + '<span>' + item + '</span></button>').join("") + '</nav>' +
      '<section class="sidebar-presence" id="sidebar-presence" aria-label="Contas online"></section>' +
      '<div class="sidebar-foot"><span class="dot"></span><span id="active-count"></span></div></aside><main class="main" id="workspace"></main></div>' +
      '<dialog id="dialog" aria-labelledby="dialog-title"></dialog>';
  }
  app.querySelectorAll<HTMLButtonElement>("[data-tab]").forEach(button => {
    if (button.dataset.tab === (tab === "Ao vivo" ? "Sessões" : tab)) button.setAttribute("aria-current", "page");
    else button.removeAttribute("aria-current");
  });
  const sessions = state?.sessions.length ?? 0;
  app.querySelector("#active-count")!.textContent = sessions ? countLabel(sessions, "sessão aberta", "sessões abertas") : "Nenhuma sessão aberta";
  app.querySelector(".sidebar-foot")?.classList.toggle("active", sessions > 0);
  const workspace = app.querySelector<HTMLElement>("#workspace")!;
  const sameSessionsPage = (tab === "Sessões" || tab === "Ao vivo") && (renderedTab === "Sessões" || renderedTab === "Ao vivo");
  const entering = !!state && tab !== renderedTab && !sameSessionsPage;
  workspace.innerHTML = '<div class="page' + (entering ? ' page-enter' : '') + '">' +
    (state ? pages[tab]() : '<div class="panel empty">' + esc(lastError || "Carregando IdleStrap…") + '</div>') + '</div>';
  const themeForm = workspace.querySelector<HTMLFormElement>("#appearance-form");
  if (themeForm) updateAppearanceForm(themeForm, appearance, savedAppearance(), true);
  presencePanel();
  syncAccountPhotos(workspace);
  syncGameDetails();
  pollPresence();
  if (tab === "Jogar") {
    if (playView === "catalog" && catalogStatus === "idle") searchCatalog(0);
  }
  if (entering) {
    if (renderedTab) window.scrollTo({ top: 0, behavior: "instant" });
  }
  if (state) renderedTab = tab;
  if (current) {
    const filter = document.querySelector<HTMLInputElement>("#filter");
    filter?.focus();
    if (caret !== null) filter?.setSelectionRange(caret, caret);
  }
}

function dialog(title: string, body: string, form: string, submit: string) {
  const element = document.querySelector<HTMLDialogElement>("#dialog");
  if (!element) return;
  element.innerHTML = '<form id="' + form + '"><h2 id="dialog-title">' + esc(title) + '</h2>' + body + '<p class="dialog-feedback" role="alert" hidden></p>' +
    '<div class="row end">' + action("dismiss", submit || form === "add-form" ? "Cancelar" : "Fechar") +
    (submit ? '<button class="primary">' + esc(submit) + '</button>' : '') + '</div></form>';
  element.oncancel = form === "add-form" ? () => { void invoke("cancel_login").catch(() => {}); } : null;
  element.showModal();
}

function updateLoginLabel(login: Snapshot["login"]) {
  const form = document.querySelector("#add-form");
  const status = form?.querySelector<HTMLElement>(".login-status");
  if (!status) return;
  const descriptions = {
    idle: "", opening: "Abrindo uma janela limpa…", waiting: "Entre no site do Roblox na janela que abriu. A conta será adicionada aqui.",
    checking: "Validando a sessão…", cancelling: "Fechando a janela de login…",
    saved: "", cancelled: "Login cancelado.", failed: login?.message ?? "Não foi possível concluir o login.",
  };
  status.textContent = descriptions[login?.state ?? "idle"];
  status.hidden = !status.textContent;
}

function editAccount(id: number) {
  const account = state?.accounts.find(account => account.id === id);
  if (!account) return;
  editing = id;
  dialog(display(account), '<label>Apelido<input name="alias" maxlength="48" value="' + esc(account.alias) +
    '"></label><label class="toggle"><input type="checkbox" name="main"' + check(account.main) + '> Conta principal</label>' +
    '<label class="toggle"><input type="checkbox" name="reconnect"' + check(account.reconnect) + '> Reconectar após queda</label>' +
    '<label class="toggle"><input type="checkbox" name="afk"' + check(account.afk) + '> Participar do Anti-AFK</label>' +
    '<div class="inline-form"><label>Clique X<input name="x" type="number" min="0" max="1000" value="' + esc(account.clickX) +
    '" placeholder="Global"></label><label>Clique Y<input name="y" type="number" min="0" max="1000" value="' + esc(account.clickY) +
    '" placeholder="Global"></label></div>', "edit-form", "Salvar");
}

function optimizeAccount(id: number) {
  const account = state?.accounts.find(item => item.id === id);
  if (!account) return;
  if (account.main) {
    dialog(display(account), '<p>Conta Principal protegida (otimizações bloqueadas).</p>', "main-protected-form", "");
    return;
  }
  editing = id;
  const config = account.optimization;
  const setting = (name: string, label: string, value = false) =>
    '<label class="toggle"><input type="checkbox" name="' + name + '"' + check(value) + '><span>' + label + '</span></label>';
  const size = config?.windowSize.join("x") ?? "320x240";
  dialog("Otimizações de " + display(account),
    '<div class="optimization-options">' +
    '<section><h3>Memória</h3>' + setting("ram", "Liberar memória residente em segundo plano", config?.enableRamTrim) +
    '<label>Intervalo em segundos<input type="number" name="interval" min="15" max="60" required value="' + (config?.ramTrimIntervalSecs ?? 45) + '"></label>' +
    setting("lowMem", "Prioridade de memória muito baixa", config?.enableLowMemPriority) + '</section>' +
    '<section><h3>CPU</h3>' + setting("cpu", "Limitar CPU da Alt", config?.enableCpuCap) +
    '<label>Teto de CPU (%)<input type="number" name="percent" min="5" max="30" required value="' + (config?.cpuCapPercent ?? 25) + '"></label>' +
    setting("eco", "Modo eficiência e temporizador do Windows", config?.enableEcoQos) +
    setting("boost", "Suspender os limites de CPU ao focar a janela", config?.boostOnFocus ?? true) + '</section>' +
    '<section><h3>Janela</h3>' + setting("shrink", "Reduzir tamanho da janela", config?.enableWindowShrink) +
    '<label>Tamanho<select name="size">' + ["160x120", "240x180", "320x240", "640x480"].map(value =>
      '<option' + chosen(size === value) + '>' + value + '</option>').join("") + '</select></label>' +
    setting("cloak", "Ocultar janela pelo DWM", config?.enableDwmCloak) + '</section>' +
    '<section><h3>FastFlags</h3><p>O Potato Mode reduz os gráficos para todas as contas da versão selecionada.</p>' +
    action("potato-mode", "Potato Mode", "", "compact") +
    action("export-flags", "Exportar FastFlags", 'data-id="' + id + '"', "compact") +
    action("clean-logs", "Limpar logs antigos", "", "quiet compact") + '</section></div>' +
    action("restore-optimization", "Desligar Tudo (Restaurar)", 'data-id="' + id + '"', "quiet"),
    "optimization-form", "Aplicar");
}

type PotatoStatus = { client: string; version: string; active: boolean; canRestore: boolean };

async function showPotatoMode() {
  const status = await invoke<PotatoStatus>("read_potato_mode");
  const description = status.active ? "As 14 FastFlags estão presentes na configuração." :
    status.canRestore ? "A configuração foi alterada. Você pode restaurar os valores anteriores." :
    "Aplica 14 ajustes de texturas, grama, iluminação, geometria, resolução e renderização.";
  const canEnable = !status.active && !status.canRestore;
  const canChange = canEnable || status.canRestore;
  document.querySelector<HTMLDialogElement>("#dialog")?.close();
  dialog("Potato Mode", '<p>' + esc(description) + '</p><p>Versão instalada: ' + esc(status.version) +
    '. Feche o Roblox para fazer alterações.</p>' +
    (canEnable ? '<label class="setting-check"><input type="checkbox" name="confirmShared" required>' +
      '<span>Aplicar a todas as contas desta versão, incluindo a Principal</span></label>' : '') +
    (canChange ? '<input type="hidden" name="client" value="' + esc(status.client) + '">' +
      '<input type="hidden" name="enabled" value="' + String(canEnable) + '">' : ''),
    "potato-form", canEnable ? "Ativar Potato Mode" : status.canRestore ? "Restaurar configurações" : "");
}

function chooseTarget(target: Target) {
  selectedTarget = target;
  launchInput = target.place ? String(target.place) : "";
  job = target.job;
  render();
}

function focusView(actionName: string, view: string) {
  app.querySelector<HTMLButtonElement>('[data-action="' + actionName + '"][data-view="' + view + '"]')?.focus({ preventScroll: true });
  app.querySelector(".view-content")?.classList.add("view-enter");
}

function switchView(button: HTMLButtonElement, view: string) {
  const previous = button.parentElement?.querySelector('[aria-pressed="true"] .view-indicator')?.getBoundingClientRect();
  const action = button.dataset.action!;
  render();
  focusView(action, view);
  if (!previous || matchMedia("(prefers-reduced-motion: reduce)").matches) return;
  const indicator = app.querySelector<HTMLElement>('[data-action="' + action + '"][aria-pressed="true"] .view-indicator');
  if (!indicator) return;
  const next = indicator.getBoundingClientRect();
  if (!next.width || !previous.width) return;
  const sameRow = Math.abs(previous.y - next.y) < 4;
  const distance = Math.max(-42, Math.min(42, previous.x - next.x));
  indicator.animate(sameRow ? [
    { transform: 'translateX(' + distance + 'px)', opacity: .45 },
    { transform: 'none', opacity: 1 },
  ] : [{ opacity: .45 }, { opacity: 1 }], { duration: 250, easing: 'cubic-bezier(.2,.75,.25,1)' });
}

async function refresh(force = false) {
  try {
    const version = ++pageVersion;
    const next = await invoke<Snapshot>("snapshot");
    if (version !== pageVersion) return;
    const before = state;
    state = next;
    presencePanel();
    syncGameDetails();
    pollPresence();
    app.querySelectorAll<HTMLElement>("[data-session-time]").forEach(element => {
      const session = sessionOf(Number(element.dataset.sessionTime));
      if (session) element.textContent = formatTime(session.seconds);
    });
    if (!overlay && !workspaceLoaded && !next.recovery) {
      restoreWorkspace(next.workspace);
      render();
      if (tab === "Sessões") {
        void invoke<Devices>("devices").then(nextDevices => {
          devices = nextDevices;
          if (tab === "Sessões" && sessionView === "windows" && gridExpanded) render();
        }).catch(() => {});
      }
    }
    if (before?.login?.state !== next.login?.state) {
      updateLoginLabel(next.login);
      if (next.login?.state === "saved") {
        document.querySelector("#add-form")?.closest("dialog")?.close();
        alert(next.settings.hideNames || !next.login.name ? "Conta adicionada." : "Conta adicionada. " + next.login.name);
        render();
        return;
      }
    }
    applyAppearance(visibleAppearance());
    selected.forEach(id => { if (!state!.accounts.some(account => account.id === id)) selected.delete(id); });
    if (playDraft.friendAccount && !state.accounts.some(account => account.id === playDraft.friendAccount)) playDraft.friendAccount = null;
    const changed = JSON.stringify(before?.sessions.map(({ seconds, ...rest }) => rest)) !==
      JSON.stringify(state.sessions.map(({ seconds, ...rest }) => rest)) ||
      JSON.stringify(before?.queue) !== JSON.stringify(state.queue) ||
      before?.can_cancel !== state.can_cancel ||
      before?.events[0]?.message !== state.events[0]?.message || before?.events[0]?.time !== state.events[0]?.time;
    let windowsChanged = false;
    if (tab === "Ao vivo" && !overlay && !next.recovery) {
      const windows = await invoke<PreviewWindow[]>("preview_windows").catch(() => previews);
      if (version !== pageVersion || (tab as Tab) !== "Ao vivo") return;
      windowsChanged = JSON.stringify(windows) !== JSON.stringify(previews);
      previews = windows;
      const activeKeys = new Set(previews.map(previewKey));
      for (const key of previewFrames.keys()) {
        if (!activeKeys.has(key)) previewFrames.delete(key);
      }
      if (enlargedPreview && !activeKeys.has(enlargedPreview)) enlargedPreview = null;
    }
    if (force || !before || before.recovery !== state.recovery || (overlay && (changed || before.settings.afk !== state.settings.afk || before.settings.hideNames !== state.settings.hideNames))) {
      render();
    } else if ((windowsChanged || changed) && (tab === "Sessões" || tab === "Contas" || tab === "Ao vivo") &&
      !document.querySelector("dialog[open]") && !document.activeElement?.matches("input, select, textarea")) {
      render();
    } else if (tab === "Contas") {
      syncAccountPhotos(app);
    }
  } catch (error) {
    if (!state && String(error) !== lastError) { lastError = String(error); render(); }
  }
}

async function frame() {
  if (!live || tab !== "Ao vivo" || capturing || document.hidden) return;
  if (!previews.length) return;
  const entry = previews[captureIndex++ % previews.length];
  const key = previewKey(entry);
  capturing = true;
  try {
    const url = await invoke<string>("preview_frame", { pid: entry[0], window: entry[1] });
    if (tab !== "Ao vivo" || !live || !previews.some(window => previewKey(window) === key) || !url.startsWith("data:image/jpeg;base64,")) return;
    const img = document.querySelector<HTMLImageElement>('[data-feed="' + key + '"]');
    const message = document.querySelector<HTMLElement>('[data-feed-message="' + key + '"]');
    if (img) {
      previewFrames.set(key, url);
      img.src = url;
      img.hidden = false;
      if (message) message.hidden = true;
    }
  } catch (error) {
    const message = document.querySelector<HTMLElement>('[data-feed-message="' + key + '"]');
    if (message && live && !previewFrames.has(key)) { message.textContent = String(error); message.hidden = false; }
  } finally { capturing = false; }
}

let serverPlace = 0;
app.addEventListener("keydown", event => {
  if (!(event.target instanceof HTMLButtonElement) || !event.target.parentElement?.matches(".view-choices")) return;
  const buttons = Array.from(event.target.parentElement.querySelectorAll("button"));
  const index = buttons.indexOf(event.target);
  const step = event.key === "ArrowLeft" ? -1 : event.key === "ArrowRight" ? 1 : 0;
  const next = step ? (index + step + buttons.length) % buttons.length : event.key === "Home" ? 0 : event.key === "End" ? buttons.length - 1 : -1;
  if (next < 0) return;
  event.preventDefault();
  buttons[next].focus({ preventScroll: true });
});

app.addEventListener("click", async event => {
  const button = (event.target as HTMLElement).closest<HTMLButtonElement>("button");
  if (!button) return;
  if (button.dataset.tab) {
    tab = button.dataset.tab as Tab;
    if (tab === "Sessões") sessionView = "windows";
    const loading = tab === "Configurações" && settingsView === "roblox" ? loadRobloxSettings() : null;
    render();
    if (tab === "Sessões") {
      devices = await invoke<Devices>("devices").catch(() => devices);
      if (tab === "Sessões" && sessionView === "windows") render();
    }
    if (loading) {
      await loading;
      paintRobloxSettings();
    }
    return;
  }
  const id = Number(button.dataset.id);
  const index = Number(button.dataset.index);
  try {
    switch (button.dataset.action) {
      case "account-filter": {
        const filter = accountFilters.find(([key]) => key === button.dataset.view)?.[0];
        if (!filter || filter === accountFilter) return;
        accountFilter = filter;
        switchView(button, filter);
        return;
      }
      case "expand-preview": {
        const key = button.dataset.preview;
        if (!key) return;
        enlargedPreview = enlargedPreview === key ? null : key;
        render();
        app.querySelector<HTMLButtonElement>('[data-preview="' + key + '"]')?.focus({ preventScroll: true });
        return;
      }
      case "density":
        if (compact === (button.dataset.view === "compact")) return;
        compact = button.dataset.view === "compact";
        switchView(button, compact ? "compact" : "comfortable");
        return;
      case "presence-account":
      case "account-detail":
        if (button.dataset.action === "presence-account") {
          tab = "Contas";
          accountFilter = "all";
          search = "";
        }
        inspectedAccount = id;
        render();
        document.querySelector<HTMLElement>("#account-detail")?.focus();
        return;
      case "account-detail-close": {
        const account = inspectedAccount ?? state!.accounts[0]?.id;
        inspectedAccount = null;
        render();
        app.querySelector<HTMLButtonElement>('[data-action="account-detail"][data-id="' + account + '"]')?.focus();
        return;
      }
      case "pick-game": {
        const game = catalogResults[index];
        if (!game) return;
        chooseTarget({ place: game.rootPlaceId, job: "", vip: "", follow: 0, launchData: "" });
        app.querySelector<HTMLButtonElement>('[data-action="pick-game"][data-index="' + index + '"]')?.focus();
        return;
      }
      case "play-view": {
        const view = playViews.find(([key]) => key === button.dataset.view)?.[0];
        if (!view || view === playView) return;
        playView = view;
        playDraft.socialOpen = view === "friends";
        switchView(button, view);
        return;
      }
      case "session-view": {
        const view = sessionViews.find(([key]) => key === button.dataset.view)?.[0];
        if (!view || button.getAttribute("aria-pressed") === "true") return;
        tab = view === "live" ? "Ao vivo" : "Sessões";
        if (view !== "live") sessionView = view;
        switchView(button, view);
        if (view === "live") void refresh();
        return;
      }
      case "settings-view": {
        const view = settingsViews.find(([key]) => key === button.dataset.view)?.[0];
        if (!view || view === settingsView) return;
        settingsView = view;
        const loading = view === "roblox" ? loadRobloxSettings() : null;
        switchView(button, view);
        if (loading) {
          await loading;
          paintRobloxSettings();
        }
        return;
      }
      case "release-notes":
        showReleaseNotes();
        return;
      case "check-updates": {
        dialog("Atualizações", '<p role="status" data-update-status>Buscando atualizações…</p>', "updates-form", "");
        const status = app.querySelector<HTMLElement>("[data-update-status]")!;
        try {
          const version = await invoke<string | null>("check_for_update");
          if (!status.isConnected || !status.closest("dialog")?.open) return;
          status.textContent = version ? "A versão " + version + " está disponível." : "Você já está na versão mais recente.";
          if (version) {
            status.insertAdjacentHTML("afterend", '<p class="muted">A atualização fecha todas as janelas do Roblox e do IdleStrap. Salve o progresso antes de continuar. O IdleStrap reabre ao terminar.</p>');
            status.parentElement?.querySelector(".row.end")?.insertAdjacentHTML("beforeend",
              action("install-update", "Atualizar e reiniciar", "", "primary"));
          }
        } catch (error) {
          status.textContent = String(error);
        }
        return;
      }
      case "install-update": {
        button.disabled = true;
        const status = app.querySelector<HTMLElement>("[data-update-status]")!;
        status.textContent = "Baixando e verificando a assinatura…";
        try {
          saveWorkspace(true);
          await writes;
          await invoke("install_update");
        } catch (error) {
          status.textContent = String(error);
          button.disabled = false;
        }
        return;
      }
      case "reload-fps": {
        const form = button.closest("form");
        if (!form) return;
        form.inert = true;
        await loadFps();
        if (form.isConnected) {
          form.outerHTML = fpsForm();
          app.querySelector<HTMLElement>('[data-action="reload-fps"]')?.focus();
        }
        return;
      }
      case "automation-reset":
        automationDraft = undefined;
        render();
        app.querySelector<HTMLElement>('#automation-form [name="afk"]')?.focus();
        return;
      case "add":
        dialog("Adicionar conta", '<p>Entre em uma janela nova do site oficial. Cada login começa com um perfil separado.</p><div class="row">' +
          action("login", "Entrar no Roblox", "", "primary") + '</div><p class="login-status" role="status" hidden></p>' +
          '<details class="options"><summary>Adicionar sessão manualmente</summary><label>Sessão Roblox<input name="session" type="password" autocomplete="off" spellcheck="false" required maxlength="8208"></label>' +
          '<button>Adicionar</button></details>', "add-form", "");
        updateLoginLabel(state?.login);
        return;
      case "login":
        updateLoginLabel({ state: "opening" });
        try { await invoke("start_login"); await refresh(); updateLoginLabel(state?.login); }
        catch (error) { updateLoginLabel({ state: "failed", message: String(error) }); }
        return;
      case "dismiss":
        if (button.closest("form")?.id === "add-form") { await invoke("cancel_login"); await refresh(); }
        document.querySelector<HTMLDialogElement>("#dialog")?.close();
        return;
      case "account-options":
        dialog(nameOf(id), '<div class="dialog-options">' +
          action("edit", "Editar conta", 'data-id="' + id + '"') +
          action("verify", "Verificar sessão", 'data-id="' + id + '"') +
          action("optimize", "Otimizações", 'data-id="' + id + '"') + '</div>', "account-options-form", "");
        return;
      case "edit": editAccount(id); return;
      case "frontpage":
        button.disabled = true;
        try { await invoke("open_frontpage", { id }); await refresh(true); }
        finally { button.disabled = false; }
        return;
      case "optimize": optimizeAccount(id); return;
      case "potato-mode": await showPotatoMode(); return;
      case "restore-optimization":
        await invoke("save_alt_optimization", { id, config: null });
        document.querySelector<HTMLDialogElement>("#dialog")?.close();
        alert("Otimizações desligadas.");
        break;
      case "export-flags":
        await invoke("export_alt_fastflags", { id });
        document.querySelector<HTMLDialogElement>("#dialog")?.close();
        alert("FastFlags exportadas. Veja a pasta fastflags na pasta de dados do IdleStrap.");
        return;
      case "clean-logs":
        document.querySelector<HTMLDialogElement>("#dialog")?.close();
        dialog("Limpar logs antigos", "<p>Remover arquivos .log do Roblox modificados há pelo menos 14 dias?</p>", "clean-logs-form", "Limpar logs");
        return;
      case "verify":
        button.disabled = true;
        prevented.delete(id);
        try {
          await invoke("verify_account", { id });
          prevented.set(id, "Sessão válida");
          button.closest("dialog")?.close();
          alert("Sessão válida.");
        }
        catch (error) { prevented.set(id, "Verificação falhou"); alert(error, true); }
        finally { button.disabled = false; }
        render(); return;
      case "select-all":
        app.querySelectorAll<HTMLInputElement>("[data-pick]").forEach(input => selected.add(Number(input.dataset.pick)));
        updateSelection(); return;
      case "clear": selected.clear(); updateSelection(); return;
      case "remove":
        dialog("Remover contas", '<p>Remover ' + selected.size + ' conta(s) do cofre local?</p>', "remove-form", "Remover"); return;
      case "go-play":
      case "go-accounts":
        tab = button.dataset.action === "go-play" ? "Jogar" : "Contas";
        render();
        app.querySelector<HTMLElement>("#workspace h1")?.focus({ preventScroll: true });
        return;
      case "diagnostics":
        button.closest("dialog")?.close();
        tab = "Sessões";
        sessionView = "activity";
        devices = await invoke<Devices>("devices").catch(() => devices);
        render();
        document.querySelector(".activity")?.scrollIntoView({ block: "nearest" });
        return;
      case "roblox-tools":
        dialog("Controles do Roblox", '<div class="dialog-options">' + action("diagnostics", "Ver atividade e diagnóstico") +
          action("close-all", "Fechar todas as janelas do Roblox", "", "danger") + '</div>', "roblox-tools-form", "");
        return;
      case "multi":
      case "multi-disable":
        button.disabled = true;
        try {
          await invoke("set_multi", { enabled: button.dataset.action === "multi" && !(state!.multi_active ?? state!.settings.multi) });
          await refresh(true);
        } finally { button.disabled = false; }
        return;
      case "close-all":
        dialog("Fechar todos os Roblox", "<p>O IdleStrap vai cancelar a fila e pedir o fechamento de todas as janelas do Roblox Player, inclusive as que foram abertas fora do app.</p>",
          "close-all-form", "Fechar todos");
        return;
      case "theme-preset":
      case "theme-reset": {
        const form = button.closest("form")!;
        appearanceDraft = button.dataset.action === "theme-preset" ? presets[index]?.colors : undefined;
        const appearance = visibleAppearance();
        applyAppearance(appearance);
        updateAppearanceForm(form, appearance, savedAppearance(), true);
        return;
      }
      case "favorite":
        dialog("Salvar favorito", '<label>Nome<input name="label" required maxlength="64"></label>', "favorite-form", "Salvar"); return;
      case "save-preset":
        dialog("Salvar perfil de lançamento", '<p>O perfil guarda o destino e as contas selecionadas.</p><label>Nome<input name="label" required maxlength="64"></label>', "preset-form", "Salvar perfil"); return;
      case "load-preset": {
        const preset = state?.presets?.[index];
        if (!preset) return;
        selected.clear();
        preset.accounts.filter(id => state!.accounts.some(account => account.id === id)).forEach(id => selected.add(id));
        chooseTarget(preset.target);
        alert("Perfil carregado. Confira a seleção e o destino antes de abrir.");
        return;
      }
      case "remove-preset": {
        const preset = state?.presets?.[index];
        if (preset) await invoke("remove_preset", { label: preset.label });
        break;
      }
      case "pick-target": {
        const target = button.dataset.kind === "favorite" ? state?.favorites[index]?.target : state?.recent[index];
        if (target) chooseTarget(target);
        return;
      }
      case "remove-favorite": {
        const favorite = state?.favorites[index];
        if (favorite) await invoke("remove_favorite", { label: favorite.label });
        break;
      }
      case "server": {
        const server = found[index];
        if (server) chooseTarget({ place: serverPlace, job: server.id, vip: "", follow: 0, launchData: "" });
        return;
      }
      case "follow-friend": {
        const friend = friends[index];
        if (friend) chooseTarget({ place: 0, job: "", vip: "", follow: friend[0].id, launchData: "" });
        return;
      }
      case "focus": await invoke("window_action", { id, action: "focus" }); return;
      case "close": await invoke("window_action", { id, action: "close" }); break;
      case "cancel": await invoke("cancel_queue"); break;
      case "overlay": await invoke("open_overlay"); return;
      case "overlay-afk": await invoke("toggle_afk", { enabled: !state?.settings.afk }); break;
      case "live": live = !live; render(); if (live) void frame(); return;
      case "backup": alert("Backup criado em " + await invoke<string>("backup")); return;
      case "webhook-test":
        button.disabled = true;
        try { await invoke("test_webhook"); alert("Mensagem de teste entregue ao Discord."); }
        finally { button.disabled = false; }
        return;
      case "webhook-remove":
        await invoke("save_webhook", { enabled: false, screenshot: false, url: "", clear: true });
        alert("Link do webhook removido.");
        break;
      case "open-data": await invoke("open_data"); return;
      default: return;
    }
    await refresh(true);
  } catch (error) { alert(error, true); }
});

app.addEventListener("input", event => {
  const input = event.target as HTMLInputElement;
  if (input.type === "color" && input.form?.id === "appearance-form") {
    appearanceDraft = readAppearanceForm(input.form);
    applyAppearance(appearanceDraft);
    updateAppearanceForm(input.form, appearanceDraft, savedAppearance(), false);
  }
  if (input.form?.id === "automation-form" && state) {
    const draft = readAutomation(input.form);
    automationDraft = JSON.stringify(draft) === JSON.stringify(initialAutomation(state.settings)) ? undefined : draft;
    updateAutomation(input.form, draft, !!automationDraft);
    return;
  }
  if (input.id === "filter") { search = input.value; render(); }
  if (input.id === "catalog-query") {
    catalogQuery = input.value;
    searchCatalog();
  }
  if (input.id === "destination") {
    launchInput = input.value;
    selectedTarget = null;
    updateLaunchReview();
  }
  if (input.id === "job") {
    job = input.value;
    if (selectedTarget) selectedTarget = { ...selectedTarget, job: job.trim() };
    updateLaunchReview();
  }
  if (input.form?.id === "follow-form") playDraft.friendUsername = input.value;
  if (input.form?.id === "servers-form") {
    const fields = { place: "serverPlace", seats: "serverSeats", ping: "serverPing" } as const;
    const field = fields[input.name as keyof typeof fields];
    if (field) playDraft[field] = input.value;
  }
  saveWorkspace();
});
app.addEventListener("error", event => {
  const image = event.target;
  if (image instanceof HTMLImageElement && image.closest(".game-art")) image.hidden = true;
}, true);
app.addEventListener("change", event => {
  const input = event.target as HTMLInputElement;
  if (input.name === "monitors" && input.form?.id === "grid-form") {
    gridMonitors = new Set(new FormData(input.form).getAll("monitors").map(Number));
  }
  if (input.form?.getAttribute("id") === "friends-form") playDraft.friendAccount = Number(input.value) || null;
  if (input.form?.id === "servers-form" && input.name === "order") playDraft.serverOrder = input.value;
  saveWorkspace();
  if (input.id === "session-filter" || input.id === "event-filter") {
    if (input.id === "session-filter") sessionFilter = input.value;
    else eventFilter = input.value;
    render();
    document.getElementById(input.id)?.focus();
    return;
  }
  if (input.dataset.pick) {
    const id = Number(input.dataset.pick);
    if (input.checked) selected.add(id); else selected.delete(id);
    updateSelection();
  }
});

app.addEventListener("toggle", event => {
  const details = event.target;
  if (details instanceof HTMLDetailsElement && details.matches(".session-grid-options") && app.contains(details)) {
    gridExpanded = details.open;
  }
}, true);

app.addEventListener("submit", async event => {
  event.preventDefault();
  const form = event.target as HTMLFormElement;
  const data = new FormData(form);
  const text = (name: string) => String(data.get(name) ?? "");
  const number = (name: string) => Number(text(name));
  const optional = (name: string) => text(name) ? number(name) : null;
  const submit = form.querySelector<HTMLButtonElement>("button:not([type=button])");
  if (submit) submit.disabled = true;
  try {
    switch (form.getAttribute("id")) {
      case "catalog-form":
        searchCatalog(0);
        return;
      case "add-form":
        await invoke("add_account", { session: text("session") });
        alert("Conta salva."); break;
      case "edit-form":
        await invoke("edit_account", { edit: { id: editing, alias: text("alias"), main: data.has("main"),
          reconnect: data.has("reconnect"), afk: data.has("afk"), clickX: optional("x"), clickY: optional("y") } });
        alert("Conta atualizada."); break;
      case "optimization-form":
        await invoke("save_alt_optimization", { id: editing, config: {
          enableRamTrim: data.has("ram"), ramTrimIntervalSecs: number("interval"),
          enableLowMemPriority: data.has("lowMem"), enableCpuCap: data.has("cpu"), cpuCapPercent: number("percent"),
          enableEcoQos: data.has("eco"), boostOnFocus: data.has("boost"), enableWindowShrink: data.has("shrink"),
          windowSize: text("size").split("x").map(Number), enableDwmCloak: data.has("cloak"),
        } });
        alert("Otimizações da Alt salvas.");
        break;
      case "clean-logs-form": {
        const count = await invoke<number>("clean_old_roblox_logs");
        alert(countLabel(count, "log antigo removido", "logs antigos removidos") + ".");
        break;
      }
      case "remove-form":
        await invoke("remove_accounts", { ids: [...selected] }); selected.clear(); break;
      case "launch-form":
        if (!selected.size || !hasDestination()) return;
        await invoke("launch", { ids: [...selected], input: launchInput, job, target: selectedTarget });
        tab = "Sessões"; sessionView = "windows";
        devices = await invoke<Devices>("devices").catch(() => devices);
        break;
      case "follow-form":
        chooseTarget(await invoke<Target>("follow_target", { username: text("username") })); return;
      case "friends-form":
        friends = await invoke<[User, Presence][]>("friends", { id: number("id") });
        if (!friends.length) alert("Nenhum amigo online encontrado."); render(); return;
      case "servers-form":
        found = await invoke<Server[]>("find_servers", { place: number("place"), seats: number("seats"), order: text("order"), maxPing: optional("ping") });
        serverPlace = number("place");
        if (!found.length) alert("Nenhum servidor com essas vagas e filtros."); render(); return;
      case "favorite-form": {
        await invoke("save_favorite", { label: text("label"), input: launchInput, job, target: selectedTarget });
        alert("Favorito salvo."); break;
      }
      case "preset-form":
        await invoke("save_preset", { label: text("label"), ids: [...selected], input: launchInput, job, target: selectedTarget });
        alert("Perfil salvo.");
        break;
      case "grid-form":
        await invoke("grid", { monitors: data.getAll("monitors").map(value => Number(value)) }); return;
      case "automation-form": {
        const values = automationValues(readAutomation(form), state!.settings);
        await invoke("save_settings", { change: { section: "automation", ...values } });
        automationDraft = undefined;
        alert("Automação salva.");
        break;
      }
      case "settings-form": {
        const change = { section: "client", hideNames: data.has("hideNames"),
          renameWindows: data.has("renameWindows"), version: text("version"), priority: text("priority") };
        await invoke("save_settings", { change }); alert("Configurações salvas."); break;
      }
      case "fps-form":
        fpsValue = await invoke<number>("save_fps", { value: number("fps"), includeMain: data.has("includeMain") });
        fpsError = "";
        alert("Limite salvo. Ele vale a partir da próxima abertura do Roblox.");
        break;
      case "potato-form": {
        const enabled = text("enabled") === "true";
        await invoke("save_potato_mode", { client: text("client"), enabled, confirmShared: data.has("confirmShared") });
        alert(enabled ? "Potato Mode configurado para a próxima abertura do Roblox." : "Configurações gráficas restauradas.");
        break;
      }
      case "appearance-form": {
        const appearance = readAppearanceForm(form);
        await invoke("save_appearance", { appearance });
        if (state) state.appearance = appearance;
        appearanceDraft = undefined;
        alert("Cores salvas.");
        break;
      }
      case "webhook-form":
        await invoke("save_webhook", { enabled: data.has("enabled"), screenshot: data.has("screenshot"), url: text("url"), clear: false });
        alert("Webhook salvo.");
        break;
      case "close-all-form": {
        const result = await invoke<{ requested: number; failed: number }>("close_all_roblox");
        form.closest("dialog")?.close();
        const message = result.requested ? "Fechamento solicitado para " + countLabel(result.requested, "cliente", "clientes") + "." :
          result.failed ? "O Windows recusou o fechamento." : "Nenhuma janela do Roblox Player encontrada.";
        alert(message + (result.failed && result.requested ? " O Windows recusou " + countLabel(result.failed, "cliente", "clientes") + "." : ""), result.failed > 0);
        break;
      }
      case "restore-form":
        dialog("Restaurar cofre", '<p>O backup substituirá as contas e as configurações atuais.</p><input type="hidden" name="filename" value="' +
          esc(text("filename")) + '">', "restore-confirm-form", "Restaurar"); return;
      case "restore-confirm-form": {
        const original = await invoke<string | null>("restore", { filename: text("filename") });
        appearanceDraft = undefined;
        automationDraft = undefined;
        alert(original ? "Backup restaurado. Cofre original preservado em " + original : "Backup restaurado.");
        break;
      }
      default: return;
    }
    form.closest("dialog")?.close();
    await refresh(true);
  } catch (error) { alert(error, true); }
  finally { if (submit) submit.disabled = false; }
});

if (!overlay) {
  installSonar();
  installMotion();
  if ("__TAURI_INTERNALS__" in window) installWindowBar(alert);
}
render();
void refresh(true);
let polling = false;
window.setInterval(() => {
  if (document.hidden || polling) return;
  polling = true;
  void refresh().finally(() => { polling = false; });
}, 1500);
document.addEventListener("visibilitychange", () => {
  if (document.hidden) saveWorkspace(true);
  else void refresh(true);
});
window.setInterval(() => void frame(), 900);
