// The Kelva user guide. One build serves two places: the node binary at /help/ (the default) and
// GitHub Pages at /kelva-bms/ (GUIDE_BASE=/kelva-bms/). Only the base path differs.
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { satteri } from '@astrojs/markdown-satteri';
import starlightLinksValidator from 'starlight-links-validator';
import { apiReference, sidebar } from './scripts/reference.mjs';

const base = process.env.GUIDE_BASE ?? '/help/';

// Pages link to each other as `/develop/build-from-source/`, without the base, so one source
// builds for both places. This prefixes the base before the link check reads the links.
const prefixed = (url) => (/^\/(?!\/)/.test(url) ? base.replace(/\/$/, '') + url : undefined);
const prefixBase = {
  name: 'kelva-prefix-base',
  link(node, ctx) {
    const url = prefixed(node.url);
    if (url) ctx.setProperty(node, 'url', url);
  },
  definition(node, ctx) {
    const url = prefixed(node.url);
    if (url) ctx.setProperty(node, 'url', url);
  },
};

// A sidebar section with every page of one folder.
const section = (label, directory) => ({
  label,
  items: [{ autogenerate: { directory, attrs: { 'data-section': directory } } }],
});

export default defineConfig({
  base,
  markdown: { processor: satteri({ mdastPlugins: [prefixBase] }) },
  trailingSlash: 'always',
  // The gate's npm licence check builds the guide once more with source maps, outside dist/
  // (scripts/check-npm-licences.py). The guide itself is built and served without them.
  vite: { build: { sourcemap: process.env.GUIDE_SOURCEMAPS === '1' } },
  integrations: [
    // First, because the pages have to be there when Starlight looks for them.
    apiReference(),
    starlight({
      title: 'Kelva BMS',
      // The drawn name stands in for the title, which stays for screen readers.
      logo: {
        light: './src/assets/kelva-logo-light.svg',
        dark: './src/assets/kelva-logo-dark.svg',
        replacesTitle: true,
      },
      description: 'Use, configure, develop and call the Kelva site node.',
      // A broken internal link, or a relative one, fails the build.
      plugins: [starlightLinksValidator()],
      // Five sections, one per surface: Product, Use, Configure, Develop, API (see README.md).
      // A section appears here when its first page lands, never as an empty page. Its pages carry the
      // section's name, by which kelva.css gives the section its icon.
      sidebar: [
        {
          label: 'Product',
          items: ['index', 'product/how-kelva-works', 'product/what-kelva-may-write'].map((slug) => ({
            slug,
            attrs: { 'data-section': 'product' },
          })),
        },
        section('Configure', 'configure'),
        section('Develop', 'develop'),
        {
          label: 'API',
          items: [
            { autogenerate: { directory: 'api', attrs: { 'data-section': 'api' } } },
            { label: 'Reference', collapsed: true, items: sidebar() },
          ],
        },
      ],
      // A page's own "Previous" or "Next" link gets the base too.
      routeMiddleware: './src/routeData.ts',
      customCss: ['./src/styles/kelva.css'],
      favicon: '/favicon.svg',
      // For a browser that shows no SVG as its tab's icon.
      head: [{ tag: 'link', attrs: { rel: 'icon', href: prefixed('/favicon.ico'), sizes: '32x32' } }],
      lastUpdated: false,
    }),
  ],
});
