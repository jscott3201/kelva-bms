// The Kelva user guide. One build serves two places: the node binary at /help/ (the default) and
// GitHub Pages at /kelva/ (GUIDE_BASE=/kelva/). Only the base path differs.
import { defineConfig } from 'astro/config';
import starlight from '@astrojs/starlight';
import { satteri } from '@astrojs/markdown-satteri';
import starlightLinksValidator from 'starlight-links-validator';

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

export default defineConfig({
  base,
  markdown: { processor: satteri({ mdastPlugins: [prefixBase] }) },
  trailingSlash: 'always',
  // The gate's npm licence check builds the guide once more with source maps, outside dist/
  // (scripts/check-npm-licences.py). The guide itself is built and served without them.
  vite: { build: { sourcemap: process.env.GUIDE_SOURCEMAPS === '1' } },
  integrations: [
    starlight({
      title: 'Kelva',
      description: 'Use, configure, develop and call the Kelva site node.',
      // A broken internal link, or a relative one, fails the build.
      plugins: [starlightLinksValidator()],
      // Five sections, one per surface: Product, Use, Configure, Develop, API (see README.md).
      // A section appears here when its first page lands, never as an empty page.
      sidebar: [
        { label: 'Product', items: ['index'] },
        { label: 'Configure', items: [{ autogenerate: { directory: 'configure' } }] },
        { label: 'Develop', items: [{ autogenerate: { directory: 'develop' } }] },
        { label: 'API', items: [{ autogenerate: { directory: 'api' } }] },
      ],
      customCss: ['./src/styles/kelva.css'],
      // A plain mark in the primary colour until the design system has a logo.
      favicon: '/favicon.svg',
      lastUpdated: false,
    }),
  ],
});
