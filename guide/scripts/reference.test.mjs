import assert from 'node:assert/strict';
import { existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { tmpdir } from 'node:os';
import { join } from 'node:path';
import { test } from 'node:test';
import { fileURLToPath } from 'node:url';

import { apiReference, pages, sidebar } from './reference.mjs';

const DOCUMENT = fileURLToPath(new URL('../../crates/kelva-api/openapi.json', import.meta.url));
const text = readFileSync(DOCUMENT, 'utf8');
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
        for (const [, code] of status === '200' ? [] : description.matchAll(/`([a-z0-9_]+)`:/g)) {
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

test('every example of the document is on a page', () => {
  const written = [...pages(real()).values()].join('\n');
  const shown = (example) => (typeof example === 'string' ? example.trimEnd() : JSON.stringify(example, null, 2));
  let count = 0;
  const look = (part) => {
    if (part === null || typeof part !== 'object') return;
    const examples = Object.values(part.examples ?? {}).map(({ value }) => value);
    for (const example of 'example' in part ? [part.example, ...examples] : examples) {
      assert.ok(written.includes(shown(example)), JSON.stringify(example));
      count += 1;
    }
    Object.values(part).forEach(look);
  };
  look(real().paths);
  assert.ok(count > 10);
});

test('the page of the errors has every code of the API once, also those of no operation', () => {
  const page = pages(real()).get('errors.md');
  const codes = [...page.matchAll(/^\| \d{3} \| `([a-z0-9_]+)` \|/gm)].map(([, code]) => code);
  assert.deepEqual(codes.toSorted(), real().components.schemas.Code.enum.toSorted());
  for (const part of page.split('\n## ').slice(1)) {
    const statuses = [...part.matchAll(/^\| (\d{3}) \|/gm)].map(([, status]) => Number(status));
    assert.deepEqual(statuses, statuses.toSorted((a, b) => a - b));
  }
  const none = page.split('## No operation')[1];
  assert.ok(none.includes('| 404 | `no_such_operation` |') && none.includes('| 405 | `method_not_allowed` |'));
});

test('a page says what is optional, what is refused, the bounds and the default', () => {
  const written = pages(real());
  const list = written.get('points/list.md');
  assert.ok(list.includes('| `limit` | query | whole number, at least 1, at most 500, `100` when left out | Optional. '));
  assert.ok(written.get('points/read.md').includes('| `id` | path | string, like `^pt_[0-9a-z]{26}$` | The id'));
  const section = (name) => written.get('types.md').split('\n## ').find((part) => part.startsWith(`${name}\n`));
  assert.ok(section('CommandRequest').includes('A field that is not named here is refused.'));
  assert.ok(!section('Claim').includes('is refused.\n\n##') && !section('Claim').includes('not named here'));
  assert.match(section('CommandRequest'), /\| `ends` \| .* \| Optional\. /);
  assert.match(section('Claim'), /\| `id` \| string \| (?!Optional)/);
  assert.match(section('Claim'), /\| `priority` \| whole number or null, at least 1, at most 16 \|/);
});

test('a page that changes something warns, and the page of a command names the way back', () => {
  const written = pages(real());
  for (const methods of Object.values(real().paths)) {
    for (const says of Object.values(methods)) {
      const page = written.get(`${slug(says.operationId)}.md`);
      assert.equal(page.includes(':::caution[For the simulator only]'), says['x-effect'] === 'change', says.operationId);
    }
  }
  const overview = written.get('index.md');
  assert.ok(overview.includes(':::caution[For the simulator only]'));
  assert.match(overview, /loopback/);
  assert.ok(overview.includes('[openapi.json](/openapi.json)'));
  assert.ok(written.get('points/command.md').includes('[`claims.release`](/reference/claims/release/)'));
});

test('paragraphs stay apart, in the words of a type and in a cell', () => {
  const types = changed(({ components: { schemas } }) => {
    schemas.Claim.description = 'One.\n\nTwo.';
    schemas.Claim.properties.id.description = 'Three.\n\nFour\nfive.';
  }).get('types.md');
  assert.ok(types.includes('## Claim\n\nOne.\n\nTwo.\n'));
  assert.ok(types.includes('| Three.<br><br>Four five. |'));
});

test('an optional field with the default null, a link to another site and brackets are shown', () => {
  const types = changed(({ components: { schemas } }) => {
    const { id, ends } = schemas.Claim.properties;
    Object.assign(id, { type: ['string', 'null'], default: null, description: 'From [0, 1]. See [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457).' });
    ends.default = null;
  }).get('types.md');
  assert.ok(types.includes('| `id` | string or null | From [0, 1]. See [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457). |'));
  assert.equal(types, changed(({ components: { schemas } }) => {
    const { id } = schemas.Claim.properties;
    Object.assign(id, { type: ['string', 'null'], description: 'From [0, 1]. See [RFC 9457](https://www.rfc-editor.org/rfc/rfc9457).' });
  }).get('types.md'));
});

test('an operation of a new group gets its page and its place', () => {
  const document = real();
  const says = structuredClone(document.paths['/api/v0/points'].get);
  document.paths['/api/v0/openapi.json'] = { get: { ...says, operationId: 'describe.openapi', tags: ['describe'] } };
  assert.ok(pages(document).has('describe/openapi.md'));
  assert.ok(sidebar(document).some(({ label }) => label === 'Describe'));
});

test('the sidebar has every page', () => {
  const items = sidebar(real());
  const groups = items.filter((item) => typeof item !== 'string');
  const named = Object.values(real().paths).flatMap(Object.values).map((says) => says.operationId.split('.')[0]);
  assert.deepEqual(groups.map(({ label }) => label.toLowerCase()), [...new Set(named)]);
  assert.ok(groups.every(({ label }) => label[0] === label[0].toUpperCase()));
  for (const name of pages(real()).keys()) {
    const slug = `reference/${name}`.replace(/(\/index)?\.md$/, '');
    const inGroup = groups.some(({ items: [{ autogenerate }] }) => slug.startsWith(`${autogenerate.directory}/`));
    assert.ok(items.includes(slug) || inGroup, name);
  }
});

test('the integration empties the folder, writes every page and the document, and watches it', () => {
  const place = mkdtempSync(join(tmpdir(), 'kelva-reference-'));
  try {
    const [folder, copy] = [join(place, 'reference'), join(place, 'public', 'openapi.json')];
    mkdirSync(join(folder, 'gone'), { recursive: true });
    writeFileSync(join(folder, 'gone', 'old.md'), 'An operation that is no more.');
    const { hooks } = apiReference({ document: DOCUMENT, folder, copy });
    const watched = [];
    hooks['astro:config:setup']({ addWatchFile: (file) => watched.push(file) });
    hooks['astro:server:setup']({ server: { watcher: { add: (file) => watched.push(file) } } });
    assert.deepEqual(watched, [DOCUMENT, DOCUMENT]);
    assert.ok(!existsSync(join(folder, 'gone')));
    const files = readdirSync(folder, { recursive: true }).filter((name) => name.endsWith('.md'));
    const written = pages(real());
    assert.deepEqual(files.toSorted(), [...written.keys()].toSorted());
    for (const [name, page] of written) assert.equal(readFileSync(join(folder, name), 'utf8'), page);
    assert.equal(readFileSync(copy, 'utf8'), text);
  } finally {
    rmSync(place, { recursive: true, force: true });
  }
});

test('what the script does not know stops it, and the message names the place', () => {
  const schemas = (change) => (document) => change(document.components.schemas);
  const claim = (change) => (document) => change(document.components.schemas.Claim.properties);
  const answer = (document) => command(document).responses[200].content['application/json'];
  const error = (document) => command(document).responses[400].content['application/problem+json'];
  const stream = (document) => document.paths['/api/v0/stream'].get.responses[200].content['text/event-stream'];
  for (const [change, words] of [
    [(document) => { document.openapi = '3.2.0'; }, /OpenAPI 3\.2\.0/],
    [(document) => { document.webhooks = {}; }, /the document has a `webhooks`/],
    [(document) => { document.info.contact = {}; }, /info has a `contact`/],
    [(document) => { document.info.license.url = 'x'; }, /the licence has a `url`/],
    [(document) => { document.info.license.name = 'Both'; }, /the licence has a name of its own/],
    [(document) => { document.components.securitySchemes = {}; }, /components has a `securitySchemes`/],
    [(document) => { document.security = [{ token: [] }]; }, /nobody signs in/],
    [(document) => { delete document.security; }, /nobody signs in/],
    [(document) => { delete document.servers; }, /one server with an `address`/],
    [(document) => { document.servers.push(document.servers[0]); }, /one server with an `address`/],
    [(document) => { document.servers[0].url = 'https://{address}'; }, /the server is at https/],
    [(document) => { document.servers[0].variables.port = {}; }, /the server has a `port`/],
    [(document) => { document.servers[0].variables.address.enum = []; }, /address of the server has a `enum`/],
    [(document) => { document.paths['x-new'] = {}; }, /"x-new" among its paths/],
    [(document) => { document.paths['/api/v0/points'].parameters = []; }, /\/api\/v0\/points has a `parameters`/],
    [(document) => { command(document).operationId = 'points.read'; }, /points\.read has the page of another/],
    [(document) => { command(document).operationId = 'command'; }, /command is a name without a group/],
    [(document) => { command(document).tags = ['others']; }, /points\.command has the tags "others"/],
    [(document) => { command(document).deprecated = true; }, /points\.command has a `deprecated`/],
    [(document) => { command(document)['x-effect'] = 'plan'; }, /points\.command has the effect "plan"/],
    [(document) => { command(document).parameters[0].style = 'label'; }, /the parameter id has a `style`/],
    [(document) => { command(document).parameters[0].schema.description = 'An id.'; }, /the parameter id has a `description`/],
    [(document) => { command(document).requestBody.description = 'x'; }, /its body, has a `description`/],
    [(document) => { command(document).requestBody.required = false; }, /its body, can be left out/],
    [(document) => { command(document).requestBody.content['text/plain'] = {}; }, /its body, has more than one media type/],
    [(document) => { delete command(document).responses[200]; }, /points\.command has no answer with the status 200/],
    [(document) => { command(document).responses[200].headers = {}; }, /points\.command 200 has a `headers`/],
    [(document) => { answer(document).encoding = {}; }, /points\.command 200 has a `encoding`/],
    [(document) => { command(document).responses[400].headers = {}; }, /points\.command 400 has a `headers`/],
    [(document) => { command(document).responses[400].description = 'Bad.'; }, /"Bad\."/],
    [(document) => { command(document).responses[400].content['text/plain'] = {}; }, /points\.command 400 has a `text\/plain`/],
    [(document) => { error(document).encoding = {}; }, /points\.command 400 has a `encoding`/],
    [(document) => { error(document).schema = { type: 'string' }; }, /another type than `Problem`/],
    [(document) => { error(document).examples = { teapot: { value: 1 } }; }, /its examples, has a `teapot`/],
    [(document) => { error(document).examples = { invalid_id: { value: 1, summary: 'x' } }; }, /example of invalid_id, has a `summary`/],
    [(document) => {
      const refusal = command(document).responses[400];
      refusal.description = refusal.description.replace('is not one of this kind', 'is bad');
    }, /gives `invalid_id` a second meaning/],
    [(document) => { stream(document).schema = { type: 'integer' }; }, /messages in something else than text/],
    [(document) => { stream(document)['x-messages'].reset.description = 'x'; }, /reset has a `description`/],
    [(document) => { delete document['x-errors-without-operation'].no_such_operation; }, /no_such_operation is in `Code`, and nothing/],
    [(document) => { document['x-errors-without-operation'].teapot = { status: 418, description: 'x' }; }, /teapot is not in `Code`/],
    [(document) => { document['x-errors-without-operation'].internal = { status: 500, description: 'x' }; }, /internal is with an operation and/],
    [(document) => { document['x-errors-without-operation'].no_such_operation.description = ''; }, /no_such_operation has no status or/],
    [(document) => { document['x-errors-without-operation'].no_such_operation.title = 'x'; }, /no_such_operation has a `title`/],
    [schemas(({ Claim }) => { Claim.maxProperties = 1; }), /Claim has a `maxProperties`/],
    [schemas(({ Claim }) => { Claim.additionalProperties = true; }), /Claim takes fields of any name/],
    [schemas(({ Claim }) => { Claim.required.push('colour'); }), /Claim needs a `colour`/],
    [schemas(({ Code }) => { Code.default = 'internal'; }), /Code has a `default`/],
    [schemas(({ Code }) => { Code.type = 'integer'; }), /Code is a choice of the type "integer"/],
    [schemas((all) => { all.Other = { type: 'string' }; }), /Other is neither an object nor a choice/],
    [schemas(({ Outcome }) => { Outcome.discriminator = {}; }), /Outcome has a `discriminator`/],
    [schemas(({ Outcome }) => { Outcome.oneOf[0] = { type: 'integer' }; }), /Outcome has a kind that is no object/],
    [schemas(({ Outcome }) => { Outcome.oneOf = [{ type: 'string' }]; }), /Outcome has a kind that names no value/],
    [schemas(({ Outcome }) => { Outcome.oneOf = [{ type: 'string', const: 'a', format: 'uri' }]; }), /Outcome has a `format`/],
    [schemas(({ AskedValue }) => { AskedValue.oneOf[0].required = []; }), /AskedValue can leave out the `kind`/],
    [schemas(({ AskedValue }) => { AskedValue.oneOf[0].properties.kind.description = 'x'; }), /AskedValue\.kind has a `description`/],
    [claim((fields) => { fields.id.maxLength = 1; }), /Claim\.id has a `maxLength`/],
    [claim((fields) => { fields.id.format = 'uri'; }), /Claim\.id has the format "uri"/],
    [claim((fields) => { fields.id = { type: 'integer', format: 'date-time' }; }), /Claim\.id has the format "date-time"/],
    [claim((fields) => { fields.id = { type: 'object' }; }), /Claim\.id is of the type "object"/],
    [claim((fields) => { fields.id = { type: 'string', items: { type: 'string' } }; }), /Claim\.id has `items`/],
    [claim((fields) => { fields.id = { type: 'array', format: 'x', items: { type: 'string' } }; }), /Claim\.id has the format "x"/],
    [claim((fields) => { fields.id = { type: 'array', items: { type: 'string', description: 'x' } }; }), /Claim\.id has a `description`/],
    [claim((fields) => { fields.id = { type: ['null', 'string'] }; }), /Claim\.id is of the types "null", "string"/],
    [claim((fields) => { fields.id = { const: 'a', type: 'string', pattern: 'a' }; }), /Claim\.id has a `pattern`/],
    [claim((fields) => { fields.id = { const: 'a', type: 'integer' }; }), /Claim\.id is "a" and of the type "integer"/],
    [claim((fields) => { fields.outcome.nullable = true; }), /Claim\.outcome has a `nullable`/],
    [claim((fields) => { fields.id = { anyOf: [{ type: 'string' }], title: 'x' }; }), /Claim\.id has a `title`/],
    [claim((fields) => { fields.id = { anyOf: [{ type: 'string', description: 'x' }] }; }), /Claim\.id has a `description`/],
    ...[[], {}, ''].map((value) => [claim((fields) => { fields.id.default = value; }), /Claim\.id has a default/]),
    [claim((fields) => { fields.id.pattern = 'a\\|b'; }), /Claim has a `\\\|` for a table/],
    [claim((fields) => { fields.id.description = 'As [`Refusal`] says.'; }), /Claim\.id has a link/],
    [claim((fields) => { fields.id.description = 'As [it](Refusal::Late) says.'; }), /Claim\.id has a link/],
    [claim((fields) => { fields.id.description = 'As [it][Late] says.'; }), /Claim\.id has a link/],
    [claim((fields) => { fields.id.description = 'As [Refusal::Late] says.'; }), /Claim\.id has a link/],
    [(document) => { command(document).description = 'See [it](/reference/).'; }, /points\.command has a link/],
    [claim((fields) => { fields.id = { type: 'array', items: true }; }), /Claim\.id takes any value/],
    [claim((fields) => { fields.id = { anyOf: [true] }; }), /Claim\.id takes any value/],
    [claim((fields) => { fields.id = true; }), /Claim\.id takes any value/],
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
