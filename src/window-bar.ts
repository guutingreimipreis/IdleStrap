import { getCurrentWindow } from "@tauri-apps/api/window";

export function installWindowBar(reportError: (message: string, error: boolean) => void) {
  const bar = document.querySelector<HTMLElement>("#window-bar")!;
  const maximize = bar.querySelector<HTMLButtonElement>('[data-window-action="maximize"]')!;
  const current = getCurrentWindow();

  async function syncMaximized() {
    const restored = await current.isMaximized();
    if (typeof restored !== "boolean") return;
    const label = restored ? "Restaurar janela" : "Maximizar janela";
    maximize.classList.toggle("is-maximized", restored);
    maximize.setAttribute("aria-label", label);
    maximize.title = label;
  }

  bar.hidden = false;
  document.body.classList.add("custom-chrome");
  let resizeFrame = 0;
  window.addEventListener("resize", () => {
    cancelAnimationFrame(resizeFrame);
    resizeFrame = requestAnimationFrame(() => { void syncMaximized().catch(console.error); });
  });
  bar.addEventListener("click", async event => {
    const button = (event.target as HTMLElement).closest<HTMLButtonElement>("[data-window-action]");
    try {
      switch (button?.dataset.windowAction) {
        case "minimize": await current.minimize(); break;
        case "maximize": await current.toggleMaximize(); await syncMaximized(); break;
        case "close": await current.close(); break;
      }
    } catch (error) {
      reportError("Não foi possível executar o comando da janela. " + String(error), true);
    }
  });
  void syncMaximized().catch(console.error);
}
