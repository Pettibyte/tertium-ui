/** Adapts the Tertium app session to the upstream React renderer. */
import { A2uiSurface, type ReactCatalogComponent } from '@a2ui/react';
import { MessageProcessor } from '@a2ui/web_core';
import { basicCatalog } from '@a2ui/web_core/catalogs/basic/v1';
import { createRoot } from 'react-dom/client';
import { tertiumCatalog } from './visibility.tsx';

/** Version the Web adapter requests when it opens an app session. */
export const APP_SESSION_VERSION = 1;
const A2UI_VERSION = '1.0';

type ModelPatch = { surfaceId: string; path: string; value: unknown };

type AppSession = {
  surface_json(): string;
  dispatch_json(action: string): string;
  close(): void;
  free(): void;
};

/** Mount a session and return its cleanup function. A checked screen override is for preview only. */
export function mountApp(container: HTMLElement, session: AppSession, previewScreen?: string): () => void {
  const processor = new MessageProcessor<ReactCatalogComponent>([basicCatalog, tertiumCatalog], (action) => {
    const { name, surfaceId, sourceComponentId, context } = action;
    const patches: ModelPatch[] = JSON.parse(session.dispatch_json(JSON.stringify({
      name, surfaceId, sourceComponentId, context,
    })));
    for (const { surfaceId, path, value } of patches) {
      apply({ version: A2UI_VERSION, updateDataModel: { surfaceId, path, value } });
    }
  });

  function apply(message: unknown) {
    const errors = processor.processMessagesWithErrors(message);
    if (errors.length > 0) throw new Error(`A2UI rejected a message: ${JSON.stringify(errors)}`);
  }

  const root = createRoot(container);
  let closed = false;
  function close() {
    if (closed) return;
    closed = true;
    root.unmount();
    processor.dispose();
    session.close();
    session.free();
  }

  try {
    apply(JSON.parse(previewScreen ?? session.surface_json()));
    const [surface] = processor.getSurfaces().values();
    if (!surface) throw new Error('The Tertium app session did not open a surface');
    root.render(<div data-tertium-app tabIndex={-1}><A2uiSurface surface={surface} /></div>);
  } catch (error) {
    close();
    throw error;
  }
  return close;
}
