import { invoke } from "@tauri-apps/api/core";

const images = new Map<number, string[]>();
const applied = new WeakMap<HTMLImageElement, string[]>();
const nextRequest = new Map<number, number>();
const retryAfter = 60_000;
const refreshAfter = 600_000;

function fill(root: HTMLElement) {
  for (const image of root.querySelectorAll<HTMLImageElement>("[data-account-photo]")) {
    const id = Number(image.dataset.accountPhoto);
    const urls = images.get(id);
    if (!urls || applied.get(image) === urls) continue;
    applied.set(image, urls);
    const sources = urls.values();
    const fallback = () => {
      const source = sources.next();
      if (source.done) {
        image.hidden = true;
        nextRequest.set(id, Date.now() + retryAfter);
      } else {
        image.src = source.value;
      }
    };
    image.onload = () => { image.hidden = false; };
    image.onerror = fallback;
    fallback();
  }
}

export function syncAccountPhotos(root: HTMLElement) {
  fill(root);
  const now = Date.now();
  const due = [...new Set(Array.from(root.querySelectorAll<HTMLImageElement>("[data-account-photo]"),
    image => Number(image.dataset.accountPhoto)))]
    .filter(id => (nextRequest.get(id) ?? 0) <= now)
    .slice(0, 50);
  if (!due.length) return;
  for (const id of due) nextRequest.set(id, now + retryAfter);
  void invoke<Record<string, string[]>>("account_photos", { ids: due }).then(photos => {
    for (const id of due) {
      if (photos[id]?.length) {
        images.set(id, photos[id]);
        nextRequest.set(id, Date.now() + refreshAfter);
      }
    }
    fill(root);
  }).catch(() => {});
}
