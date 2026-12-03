/** Implementation of VisibilityContainer for the A2UI React renderer. */
import { createComponentImplementation, type ReactCatalogComponent } from '@a2ui/react';
import { Catalog } from '@a2ui/web_core';
import { componentId, dynamicBoolean } from '@a2ui/web_core/v1_0';
import { useLayoutEffect, useRef } from 'react';
import { z } from 'zod';
import definition from '../../../../catalogs/tertium/v1/catalog.json';

const visibility = createComponentImplementation({
  name: 'VisibilityContainer',
  schema: z.object({ visible: dynamicBoolean(), child: componentId() }),
}, ({ props, buildChild }) => {
  const section = useRef<HTMLDivElement>(null);
  useLayoutEffect(() => {
    const element = section.current;
    if (!element) return;
    // Move focus before hiding the section, while its active child is still available.
    const hidden = props.visible !== true;
    if (hidden && element.contains(document.activeElement)) {
      element.closest<HTMLElement>('[data-tertium-app]')?.focus();
    }
    element.hidden = hidden;
  }, [props.visible]);
  return <div ref={section}>{buildChild(props.child)}</div>;
});

/** Register alongside the upstream Basic Catalog, never in place of it. */
export const tertiumCatalog = new Catalog<ReactCatalogComponent>(
  definition.catalogId, '1.0', [visibility],
);
