import { APP_SESSION_VERSION, mountApp } from '../../hosts/web/src/react/host.tsx';
import init, { open_web_app_session } from './pkg/app.js';

async function start(app: HTMLElement) {
  await init();
  const close = mountApp(app, open_web_app_session(APP_SESSION_VERSION));
  window.addEventListener('pagehide', (event) => {
    if (!event.persisted) close();
  });
}

const app = document.querySelector<HTMLElement>('#app');
if (!app) throw new Error('Missing app container');
void start(app).catch((error) => {
  app.textContent = 'Could not start the Tertium app.';
  console.error(error);
});
