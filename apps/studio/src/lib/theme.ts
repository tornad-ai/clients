// Dark by default; the choice is remembered per machine.
export type Theme = 'dark' | 'light';
const KEY = 'tornad-theme';

export function loadTheme(): Theme {
  try {
    return localStorage.getItem(KEY) === 'light' ? 'light' : 'dark';
  } catch {
    return 'dark';
  }
}

export function applyTheme(theme: Theme) {
  document.documentElement.dataset.theme = theme;
  try {
    localStorage.setItem(KEY, theme);
  } catch {
    // Storage can be unavailable; the theme still applies for this run.
  }
}

export function compactRows(): boolean {
  try {
    return localStorage.getItem('tornad-density') !== 'comfortable';
  } catch {
    return true;
  }
}
export function saveDensity(compact: boolean) {
  try {
    localStorage.setItem('tornad-density', compact ? 'compact' : 'comfortable');
  } catch {
    // Keep the session preference even if storage is unavailable.
  }
}
