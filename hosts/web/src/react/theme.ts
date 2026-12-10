/** Select the shared stylesheet rules for an app. The browser owns system appearance. */
import './tertium.css';

/** Host settings from the checked manifest. Color and scale tokens arrive in a stylesheet. */
export type ThemeOptions = {
  mode?: 'system' | 'light' | 'dark';
  density?: 'comfortable' | 'compact';
};

/** Apply the theme to the persistent shell and every surface inside it. */
export function mountTheme(container: HTMLElement, { mode = 'system', density = 'comfortable' }: ThemeOptions = {}) {
  container.classList.add('tertium-web');
  container.dataset.tertiumMode = mode;
  container.dataset.tertiumDensity = density;
  return () => {
    container.classList.remove('tertium-web');
    container.removeAttribute('data-tertium-mode');
    container.removeAttribute('data-tertium-density');
  };
}
