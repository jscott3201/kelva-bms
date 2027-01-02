import { defineRouteMiddleware } from '@astrojs/starlight/route-data';

// A page may name its own "Previous" or "Next" page in its front matter, as a link without the base,
// like every link of the guide. Starlight takes such a link as it stands, so the base goes on here.
// The link check reads the entry after this, and fails the build for a page that is not there.
export const onRequest = defineRouteMiddleware((context) => {
  const route = context.locals.starlightRoute;
  for (const side of ['prev', 'next'] as const) {
    const own = route.entry.data[side];
    const shown = route.pagination[side];
    if (typeof own !== 'object' || !own.link?.startsWith('/') || !shown) continue;
    const link = import.meta.env.BASE_URL.replace(/\/$/, '') + own.link;
    // A copy: the entry is the collection's own, and a second render must not add the base twice.
    route.entry = { ...route.entry, data: { ...route.entry.data, [side]: { ...own, link } } };
    shown.href = link;
  }
});
