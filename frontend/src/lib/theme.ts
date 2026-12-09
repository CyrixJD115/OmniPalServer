/**
 * Theme engine — palettes × custom accent × UI density × font scale.
 *
 * A palette is pure CSS: each id maps to a `[data-theme='id']` block in
 * src/themes/ (the PalStudio palettes, copied verbatim). Switching rewrites
 * `data-theme` on <html>; nothing else in the app needs to know a theme
 * exists. Preferences persist through the same localStorage-backed store as
 * the other panel state, and app.html applies them before first paint so
 * there is no flash of the wrong palette.
 *
 * The custom theme has no block of its own. It keeps the default (dark)
 * palette and derives its PRIMARY ramp from one hex (`accentRamp`), set
 * inline on <html>; app.html's inline script carries a byte-equivalent copy
 * of that function — keep the two in sync.
 */
import { persisted } from './persisted.ts';

export type ThemeId =
  | 'dark'
  | 'frontier'
  | 'light'
  | 'grizzbolt'
  | 'sakurajima'
  | 'wildlands'
  | 'ancient'
  | 'lamball'
  | 'custom';

export type UiDensity = 'comfortable' | 'compact';

export interface ThemeMeta {
  id: ThemeId;
  label: string;
  /** Short blurb shown under the label in the picker. */
  hint: string;
}

/**
 * The palettes, in picker order. "Light" and "Lamball" paint a light
 * background; every other one is dark (see LIGHT_THEMES).
 */
export const THEMES: ThemeMeta[] = [
  { id: 'dark', label: 'Dark', hint: 'Classic blue and purple on charcoal' },
  { id: 'frontier', label: 'Frontier', hint: 'Paldium cyan and Palworld gold' },
  { id: 'light', label: 'Light', hint: 'Daylight slate' },
  { id: 'grizzbolt', label: 'Grizzbolt', hint: 'Volt yellow and storm indigo' },
  { id: 'sakurajima', label: 'Sakurajima', hint: 'Blossom pink and lavender' },
  { id: 'wildlands', label: 'Wildlands', hint: 'Jade and meadow green' },
  { id: 'ancient', label: 'Ancient Tech', hint: 'Violet, teal and rose' },
  { id: 'lamball', label: 'Lamball', hint: 'Wool cream with sky blue' },
  { id: 'custom', label: 'Custom', hint: 'Dark palette, your own accent' },
];

/** Palettes with a light background (by `--color-surface-950` in src/themes). */
export const LIGHT_THEMES: ReadonlySet<ThemeId> = new Set<ThemeId>(['light', 'lamball']);

const isThemeId = (v: unknown): v is ThemeId =>
  typeof v === 'string' && THEMES.some((t) => t.id === v);
const isDensity = (v: unknown): v is UiDensity =>
  v === 'comfortable' || v === 'compact';

/** Persisted palette choice. Keys mirror the pre-paint script in app.html. */
export const theme = persisted<ThemeId>('op.theme', 'dark');
/** Base color for the 'custom' theme (any #rrggbb). */
export const customAccent = persisted<string>('op.theme-custom-hex', '#2b87f5');
export const uiDensity = persisted<UiDensity>('op.ui-density', 'comfortable');
/** UI font-size multiplier (0.9–1.2); drives the root font-size. */
export const uiFontScale = persisted<number>('op.ui-font-scale', 1);

export const isHexColor = (v: unknown): v is string =>
  typeof v === 'string' && /^#[0-9a-fA-F]{6}$/.test(v);

const CUSTOM_FALLBACK = '#2b87f5';
const LEGACY_MODE_KEY = 'op.theme-mode';

// ─── custom accent ramp ───────────────────────────────────────────────────────

export const ACCENT_STOPS = ['50', '100', '200', '300', '400', '500', '600', '700', '800', '900', '950'] as const;

/** Lightness per ramp stop, mirroring the hand-tuned preset ramps. */
const STOP_LIGHTNESS = [0.97, 0.94, 0.86, 0.76, 0.66, 0.56, 0.48, 0.41, 0.34, 0.28, 0.20];
/** Saturation tapers off toward the pale end so 50/100 don't look neon. */
const STOP_SATURATION = [0.35, 0.5, 0.75, 0.9, 0.95, 1, 1, 1, 1, 1, 1];

/** Which foreground reads on a fill: `dark` = surface-950, `light` = surface-50. */
export type Contrast = 'dark' | 'light';

function hslToRgb(h: number, s: number, l: number): [number, number, number] {
  const c = (1 - Math.abs(2 * l - 1)) * s;
  const hp = (((h % 360) + 360) % 360) / 60;
  const x = c * (1 - Math.abs((hp % 2) - 1));
  let r = 0, g = 0, b = 0;
  if (hp < 1) { r = c; g = x; }
  else if (hp < 2) { r = x; g = c; }
  else if (hp < 3) { g = c; b = x; }
  else if (hp < 4) { g = x; b = c; }
  else if (hp < 5) { r = x; b = c; }
  else { r = c; b = x; }
  const m = l - c / 2;
  const to255 = (v: number) => Math.round(Math.min(255, Math.max(0, (v + m) * 255)));
  return [to255(r), to255(g), to255(b)];
}

/** WCAG relative luminance of an sRGB color. */
function luminance([r, g, b]: [number, number, number]): number {
  const lin = (v: number) => {
    const c = v / 255;
    return c <= 0.04045 ? c / 12.92 : ((c + 0.055) / 1.055) ** 2.4;
  };
  return 0.2126 * lin(r) + 0.7152 * lin(g) + 0.0722 * lin(b);
}

/**
 * Derive the primary ramp from one base hex. `primary` holds the eleven
 * `r g b` channel triplets for `--color-primary-<stop>`; `contrast` says
 * which foreground reads on each of them (`--color-primary-contrast-<stop>`),
 * decided per stop from its luminance so a pale yellow gets dark text where
 * a deep blue gets light.
 */
export function accentRamp(hex: string): { primary: string[]; contrast: Contrast[] } {
  if (!isHexColor(hex)) return accentRamp(CUSTOM_FALLBACK);
  const r0 = parseInt(hex.slice(1, 3), 16) / 255;
  const g0 = parseInt(hex.slice(3, 5), 16) / 255;
  const b0 = parseInt(hex.slice(5, 7), 16) / 255;
  const max = Math.max(r0, g0, b0);
  const min = Math.min(r0, g0, b0);
  const l = (max + min) / 2;
  let h = 0;
  let s = 0;
  if (max !== min) {
    const d = max - min;
    s = l > 0.5 ? d / (2 - max - min) : d / (max + min);
    if (max === r0) h = (g0 - b0) / d + (g0 < b0 ? 6 : 0);
    else if (max === g0) h = (b0 - r0) / d + 2;
    else h = (r0 - g0) / d + 4;
    h *= 60;
  }
  const rgb = STOP_LIGHTNESS.map((stopL, i) => hslToRgb(h, s * STOP_SATURATION[i], stopL));
  return {
    primary: rgb.map(([r, g, b]) => `${r} ${g} ${b}`),
    contrast: rgb.map((c) => (luminance(c) > 0.2 ? 'dark' : 'light')),
  };
}

// ─── persistence ──────────────────────────────────────────────────────────────

function readStored<T>(key: string, guard: (v: unknown) => v is T, fallback: T): T {
  try {
    const raw = localStorage.getItem(key);
    if (raw !== null) {
      const parsed = JSON.parse(raw);
      if (guard(parsed)) return parsed;
    }
  } catch { /* corrupt or unavailable — keep the default */ }
  return fallback;
}

/**
 * Before the PalStudio design system the panel stored an accent id plus a
 * light/dark/system mode. Carry a saved preference over once: a light mode
 * (explicit, or the system's) becomes the Light palette, anything else the
 * Dark one; a custom accent stays custom.
 */
function migrateLegacy(): void {
  if (typeof localStorage === 'undefined') return;
  const raw = localStorage.getItem('op.theme');
  if (raw === null) return;
  let current: unknown;
  try { current = JSON.parse(raw); } catch { current = undefined; }
  if (isThemeId(current)) return;
  let mode: unknown;
  try { mode = JSON.parse(localStorage.getItem(LEGACY_MODE_KEY) ?? 'null'); } catch { mode = undefined; }
  const light = mode === 'light'
    || (mode === 'system' && typeof matchMedia !== 'undefined' && matchMedia('(prefers-color-scheme: light)').matches);
  const next: ThemeId = current === 'custom' ? 'custom' : light ? 'light' : 'dark';
  localStorage.setItem('op.theme', JSON.stringify(next));
  localStorage.removeItem(LEGACY_MODE_KEY);
}
migrateLegacy();

// ─── applying ─────────────────────────────────────────────────────────────────

function accentVars(hex: string): Record<string, string> {
  const { primary, contrast } = accentRamp(hex);
  const vars: Record<string, string> = {};
  ACCENT_STOPS.forEach((stop, i) => {
    vars[`--color-primary-${stop}`] = primary[i];
    vars[`--color-primary-contrast-${stop}`] = contrast[i] === 'dark' ? 'var(--color-surface-950)' : 'var(--color-surface-50)';
  });
  return vars;
}

function applyToDocument(id: ThemeId) {
  if (typeof document === 'undefined') return;
  const root = document.documentElement;
  root.dataset.theme = id;
  // Skeleton's `dark:` variants and color pairings are keyed on this class
  // (see app.css); the two light palettes switch color-scheme in CSS.
  root.classList.add('dark');
  // The custom theme has no static CSS block: its ramp is set inline. Any
  // leftover inline values from a previous custom session are removed so
  // presets are not shadowed.
  ACCENT_STOPS.forEach((stop) => {
    root.style.removeProperty(`--color-primary-${stop}`);
    root.style.removeProperty(`--color-primary-contrast-${stop}`);
  });
  if (id === 'custom') {
    const vars = accentVars(readStored('op.theme-custom-hex', isHexColor, CUSTOM_FALLBACK));
    for (const [name, value] of Object.entries(vars)) root.style.setProperty(name, value);
  }
}

function applyUi(root: HTMLElement = document.documentElement) {
  root.dataset.density = readStored('op.ui-density', isDensity, 'comfortable');
  const scale = readStored('op.ui-font-scale', (v): v is number => typeof v === 'number' && v >= 0.9 && v <= 1.2, 1);
  root.style.fontSize = `${Math.round(scale * 100)}%`;
}

/**
 * Wire up live switching. Called once from the root layout; the pre-paint
 * script in app.html already set the attributes before hydration.
 */
export function initTheme(): () => void {
  const root = document.documentElement;
  applyToDocument(readStored('op.theme', isThemeId, 'dark'));
  applyUi(root);

  const unsubTheme = theme.subscribe((id) => {
    if (!isThemeId(id)) return;
    applyToDocument(id);
  });
  const unsubAccent = customAccent.subscribe(() => {
    if (readStored('op.theme', isThemeId, 'dark') !== 'custom') return;
    applyToDocument('custom');
  });
  const unsubDensity = uiDensity.subscribe(() => applyUi(root));
  const unsubScale = uiFontScale.subscribe(() => applyUi(root));

  return () => {
    unsubTheme();
    unsubAccent();
    unsubDensity();
    unsubScale();
  };
}
