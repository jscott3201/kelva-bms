import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';

import { pages } from './reference.mjs';

const text = readFileSync(new URL('../../crates/kelva-api/openapi.json', import.meta.url), 'utf8');
const real = () => JSON.parse(text);

/** The pages of the real document after `change` changed it. */
function changed(change) {
  const document = real();
  change(document);
  return pages(document);
}

const slug = (name) => name.replace('.', '/');
const command = (document) => document.paths['/api/v0/points/{id}/commands'].post;

test('every operation has a page with its parameters, its codes and what it changes', () => {
  const written = pages(real());
  for (const [path, methods] of Object.entries(real().paths)) {
    for (const [method, says] of Object.entries(methods)) {
      const name = says.operationId;
      const page = written.get(`${slug(name)}.md`);
      assert.ok(page.includes(`${method.toUpperCase()} ${path}\n`), name);
      assert.ok(written.get('index.md').includes(`(/reference/${slug(name)}/)`), name);
      assert.equal(page.includes('**It changes something'), says['x-effect'] === 'change', name);
      for (const parameter of says.parameters) assert.ok(page.includes(`| \`${parameter.name}\` | ${parameter.in} |`));
      const anyRequest = written.get('errors.md').split('## Some operations')[0];
      for (const [status, { description }] of Object.entries(says.responses)) {
        for (const [, code] of status === '200' ? [] : description.matchAll(/`([a-z_]+)`:/g)) {
          const row = `| ${status} | \`${code}\` |`;
          assert.ok(page.includes(row) !== anyRequest.includes(row), `${name}: ${code}`);
        }
      }
    }
  }
});

test('every type is described with all its fields and values', () => {
  const types = pages(real()).get('types.md');
  const sections = new Map(types.split('\n## ').map((part) => [part.split('\n')[0], part]));
  for (const [name, schema] of Object.entries(real().components.schemas)) {
    const section = sections.get(name);
    for (const kind of [schema, ...(schema.oneOf ?? [])]) {
      const words = [kind.const, ...(kind.enum ?? []), ...Object.keys(kind.properties ?? {})].filter(Boolean);
      for (const word of words) assert.ok(section.includes(`\`${word}\``), `${name}: ${word}`);
    }
  }
});

test('the page of the stream names every message with its type', () => {
  const page = pages(real()).get('stream/follow.md');
  const kinds = real().paths['/api/v0/stream'].get.responses[200].content['text/event-stream']['x-messages'];
  assert.ok(Object.keys(kinds).length > 1);
  for (const [kind, { $ref }] of Object.entries(kinds)) {
    const name = $ref.split('/').at(-1);
    assert.ok(page.includes(`| \`${kind}\` | [\`${name}\`](/reference/types/#${name.toLowerCase()}) |`), kind);
  }
});

test('what the script does not know stops it, wherever it stands', () => {
  for (const [change, words] of [
    [(document) => { document.webhooks = {}; }, /`webhooks`/],
    [(document) => { document.components.securitySchemes = {}; }, /`securitySchemes`/],
    [(document) => { document.security = [{ token: [] }]; }, /nobody signs in/],
    [(document) => { delete document.servers; }, /`address`/],
    [(document) => { command(document).deprecated = true; }, /points\.command has a `deprecated`/],
    [(document) => { command(document)['x-effect'] = 'plan'; }, /"plan"/],
    [(document) => { command(document).parameters[0].style = 'label'; }, /`style`/],
    [(document) => { command(document).responses[400].description = 'Bad.'; }, /"Bad\."/],
    [(document) => { command(document).responses[400].headers = {}; }, /`headers`/],
    [(document) => { command(document).responses[200].headers = {}; }, /points\.command 200 has a `headers`/],
    [(document) => { command(document).requestBody.content['text/plain'] = {}; }, /more than one media type/],
    [(document) => { document.components.schemas.Claim.maxProperties = 1; }, /Claim has a `maxProperties`/],
    [(document) => { document.components.schemas.Claim.properties.id.maxLength = 1; }, /Claim\.id has a `maxLength`/],
    [(document) => { document.components.schemas.Claim.properties.id.format = 'uri'; }, /Claim\.id has the format "uri"/],
    [(document) => { document.components.schemas.Claim.additionalProperties = true; }, /fields of any name/],
    [(document) => { document.components.schemas.Outcome.oneOf[0] = { type: 'integer' }; }, /Outcome/],
  ]) {
    assert.throws(() => changed(change), words);
  }
});

/** The path of every part of the document. An example is one part: the pages show it as it is. */
function parts(part, path = []) {
  if (part === null || typeof part !== 'object') return [path];
  const example = path.at(-1) === 'example' || (path.at(-1) === 'value' && path.at(-3) === 'examples');
  return [path, ...(example ? [] : Object.entries(part).flatMap(([key, value]) => parts(value, [...path, key])))];
}

test('no part of the document can come, go or change without a page that shows it or a build that stops', () => {
  const document = real();
  const now = JSON.stringify([...pages(document)]);
  const lost = [];
  /** Puts `value` at `key` of `holder` for one build, or nothing when it is undefined. */
  const attempt = (what, holder, key, value) => {
    const before = Array.isArray(holder) ? [...holder] : { ...holder };
    if (value !== undefined) holder[key] = value;
    else if (Array.isArray(holder)) holder.splice(key, 1);
    else delete holder[key];
    try {
      if (JSON.stringify([...pages(document)]) === now) lost.push(what);
    } catch (stop) {
      assert.ok(stop instanceof Error);
    }
    if (Array.isArray(holder)) holder.splice(0, holder.length, ...before);
    else {
      for (const name of Object.keys(holder)) delete holder[name];
      Object.assign(holder, before);
    }
  };
  for (const path of parts(document)) {
    const holder = path.slice(0, -1).reduce((part, key) => part[key], document);
    const part = path.length ? holder[path.at(-1)] : document;
    const name = path.join(' > ');
    if (part !== null && typeof part === 'object' && !Array.isArray(part)) {
      attempt(`a new key in ${name}`, part, 'x-new', true);
      attempt(`another description of ${name}`, part, 'description', 'Something new.');
    }
    if (!path.length) continue;
    // The pages say "whole number" or "number" whatever its size, and what is not required is optional.
    const same = (path.at(-1) === 'format' && part !== 'date-time') || (path.at(-1) === 'required' && part === false);
    if (!same) attempt(`${name} left out`, holder, path.at(-1), undefined);
    const other = { string: `${part}x`, number: part + 1, boolean: !part }[typeof part] ?? 'x';
    attempt(`another ${name}`, holder, path.at(-1), other);
  }
  assert.equal(JSON.stringify([...pages(document)]), now);
  assert.deepEqual(lost, []);
});

test('words of the document cannot break a table or begin an element', () => {
  const types = changed(({ components }) => {
    components.schemas.Claim.properties.id.description = 'One | two,\n<script> and `a<b`.';
  }).get('types.md');
  assert.ok(types.includes('| One \\| two, &lt;script> and `a<b`. |'));
});
