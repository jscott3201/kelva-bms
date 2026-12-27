import { defineCollection } from 'astro:content';
import { z } from 'astro/zod';
import { docsLoader } from '@astrojs/starlight/loaders';
import { docsSchema } from '@astrojs/starlight/schema';

// Every page says it, because a search engine leads to any of them. docs/release.md, "Correct what the
// release makes untrue", names when it changes.
const banner = z
  .object({ content: z.string() })
  .default({
    content: 'There is no release to install yet. This guide describes version 0.2.0, for a simulated device only.',
  });

export const collections = {
  docs: defineCollection({ loader: docsLoader(), schema: docsSchema({ extend: z.object({ banner }) }) }),
};
