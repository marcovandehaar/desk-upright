// Small rendering helpers shared by every window: state goes into `data-*` attributes and CSS
// variables on the root, text into `[data-bind]` elements, and only when it actually changed.

const root = document.documentElement;

export function setData(key: string, value: string | boolean | number, el: HTMLElement = root): void {
  const v = String(value);
  if (el.dataset[key] !== v) el.dataset[key] = v;
}

export function setVar(name: string, value: string, el: HTMLElement = root): void {
  if (el.style.getPropertyValue(name) !== value) el.style.setProperty(name, value);
}

export function setAttr(el: Element, name: string, value: string): void {
  if (el.getAttribute(name) !== value) el.setAttribute(name, value);
}

export function setText(el: Element, text: string): void {
  if (el.textContent !== text) el.textContent = text;
}

const bound = new Map<string, string>();

/** Set the text of every `[data-bind=key]` element, skipping untouched ones. */
export function bindText(key: string, text: string): void {
  if (bound.get(key) === text) return;
  bound.set(key, text);
  for (const el of document.querySelectorAll<HTMLElement>(`[data-bind="${key}"]`)) el.textContent = text;
}

/**
 * The seated-figure glyph: head and torso lean together by `--tilt` around the hip; the seat
 * stays put. Same drawing as the app icon.
 */
export function figure(size: number): string {
  return `<svg class="figure" width="${size}" height="${size}" viewBox="0 0 24 24" aria-hidden="true">
    <g class="torso"><circle cx="8.5" cy="4.2" r="2.6"/><path d="M8.5 8.4V15"/></g>
    <path d="M8.5 15H15.5V20.5"/>
  </svg>`;
}

/** WebView2's context menu (Reload, Inspect…) has no place in a finished app. */
export function suppressContextMenu(): void {
  if (import.meta.env.DEV) return;
  document.addEventListener("contextmenu", (e) => e.preventDefault());
}
