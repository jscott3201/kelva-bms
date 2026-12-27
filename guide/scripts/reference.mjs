// Writes the reference pages of the API from the OpenAPI document of the node, crates/kelva-api/openapi.json.
//
// The pages are Markdown, so the guide builds them like any other: with its search, its link check and its
// look. Nobody edits them and git ignores them (src/content/docs/reference/, and public/openapi.json). Each type is described once and
// linked to from everywhere else, so a page stays short however many operations use the type.
//
// It fails on anything in the document that it does not know, so that nothing is left out of the pages
// unnoticed. When it does, teach it here.
import { copyFileSync, mkdirSync, readFileSync, rmSync, writeFileSync } from 'node:fs';
import { dirname, join } from 'node:path';
import { fileURLToPath } from 'node:url';

const DOCUMENT = fileURLToPath(new URL('../../crates/kelva-api/openapi.json', import.meta.url));
// The document itself, for whoever wants it as a file.
const COPY = fileURLToPath(new URL('../public/openapi.json', import.meta.url));
const FOLDER = fileURLToPath(new URL('../src/content/docs/reference/', import.meta.url));

/** Writes the pages anew before each build, and in development whenever the document changes. A test names other places. */
export function apiReference({ document = DOCUMENT, folder = FOLDER, copy = COPY } = {}) {
  return {
    name: 'kelva-api-reference',
    hooks: {
      'astro:config:setup': ({ addWatchFile }) => {
        addWatchFile(document);
        const written = pages(read(document));
        rmSync(folder, { recursive: true, force: true });
        for (const [name, text] of written) {
          const file = join(folder, name);
          mkdirSync(dirname(file), { recursive: true });
          writeFileSync(file, text);
        }
        mkdirSync(dirname(copy), { recursive: true });
        copyFileSync(document, copy);
      },
      // The document lies outside of the guide's folder, where Vite looks at nothing by itself.
      'astro:server:setup': ({ server }) => {
        server.watcher.add(document);
      },
    },
  };
}

const read = (document) => JSON.parse(readFileSync(document, 'utf8'));

/** The items of the sidebar: the overview, a group for each kind of operation, the error codes and the types. */
export function sidebar(document = read(DOCUMENT)) {
  const names = Object.values(document.paths).flatMap((methods) => Object.values(methods).map((says) => says.operationId));
  const groups = [...new Set(names.map((name) => name.split('.')[0]))];
  return [
    'reference',
    ...groups.map((group) => ({
      label: group[0].toUpperCase() + group.slice(1),
      items: [{ autogenerate: { directory: `reference/${group}` } }],
    })),
    'reference/errors',
    'reference/types',
  ];
}

/** The text of every page, by the name of its file. */
export function pages(document) {
  known('the document', document, [
    'openapi', 'info', 'servers', 'security', 'paths', 'components', 'x-errors-without-operation',
  ]);
  known('components', document.components, ['schemas']);
  if (!/^3\.1\.\d+$/.test(document.openapi)) fail('the document', `is written in OpenAPI ${document.openapi}`);
  if (document.security?.length !== 0) fail('the document', 'does not say that nobody signs in');
  const operations = Object.entries(document.paths).flatMap(([path, methods]) => {
    if (!path.startsWith('/')) fail('the document', `has "${path}" among its paths`);
    known(path, methods, ['get', 'put', 'post', 'patch', 'delete']);
    return Object.entries(methods).map(([method, says]) => operation(method, path, says));
  });
  // What every operation can answer is said once.
  const always = operations[0].errors.filter(({ code }) =>
    operations.every(({ errors }) => errors.some((error) => error.code === code)),
  );
  const isAlways = ({ code }) => always.some((error) => error.code === code);
  const others = withoutOperation(document, operations);
  const written = new Map([
    ['index.md', index(document, operations)],
    ['errors.md', errorsPage(operations, always, others)],
    ['types.md', typesPage(document.components.schemas)],
  ]);
  operations.forEach((operation, order) => {
    const file = `${operation.slug}.md`;
    if (written.has(file)) fail(operation.name, 'has the page of another operation');
    written.set(file, operationPage(operation, isAlways, order, operations));
  });
  return written;
}

function fail(where, what) {
  throw new Error(`${where} ${what}. Teach guide/scripts/reference.mjs what to write for it.`);
}

/** Fails when `part` has a key that the pages would leave out. */
function known(where, part, keys) {
  for (const key of Object.keys(part)) {
    if (!keys.includes(key)) fail(where, `has a \`${key}\`, which the pages do not know`);
  }
}

/** The codes that a request gets which reaches no operation. Every code of the API is here or with an operation. */
function withoutOperation(document, operations) {
  const others = Object.entries(document['x-errors-without-operation'] ?? {}).map(([code, says]) => {
    known(`the error ${code}`, says, ['status', 'description']);
    if (!says.status || !says.description) fail(`the error ${code}`, 'has no status or no description');
    return { status: String(says.status), code, title: says.description };
  });
  others.sort((a, b) => a.status - b.status);
  const given = [...operations.flatMap(({ errors }) => errors), ...others].map(({ code }) => code);
  const codes = document.components.schemas.Code?.enum ?? [];
  for (const code of codes) if (!given.includes(code)) fail(`the error ${code}`, 'is in `Code`, and nothing says what it means');
  for (const code of given) if (!codes.includes(code)) fail(`the error ${code}`, 'is not in `Code`');
  for (const { code } of others) {
    if (given.indexOf(code) !== given.lastIndexOf(code)) fail(`the error ${code}`, 'is with an operation and without one');
  }
  return others;
}

const ERROR = /^- `([a-z0-9_]+)`: (.+)$/;

const PROBLEM = '{"$ref":"#/components/schemas/Problem"}';

/** What the document says of one operation. */
function operation(method, path, says) {
  const name = says.operationId;
  known(name, says, [
    'operationId', 'tags', 'summary', 'description', 'parameters', 'requestBody', 'responses', 'x-effect',
  ]);
  const [group, ...rest] = name.split('.');
  if (!rest.length) fail(name, 'is a name without a group');
  if (says.tags.join() !== group) fail(name, `has the tags "${says.tags.join()}"`);
  const { 200: answer, ...refusals } = says.responses;
  if (!answer) fail(name, 'has no answer with the status 200');
  known(`${name} 200`, answer, ['description', 'content']);
  const errors = Object.entries(refusals).flatMap(([status, { description, content, ...more }]) => {
    const where = `${name} ${status}`;
    known(where, more, []);
    known(where, content, ['application/problem+json']);
    const { schema, examples = {}, ...others } = content['application/problem+json'];
    known(where, others, []);
    if (JSON.stringify(schema) !== PROBLEM) fail(where, 'has another type than `Problem`');
    const lines = description.split('\n').map((line) => {
      const [, code, title] = ERROR.exec(line) ?? fail(where, `says "${line}", which is no code`);
      return { status, code, title, example: examples[code]?.value };
    });
    known(`${where}, its examples,`, examples, lines.map(({ code }) => code));
    for (const [code, example] of Object.entries(examples)) known(`${where}, its example of ${code},`, example, ['value']);
    return lines;
  });
  return { name, method: method.toUpperCase(), path, says, answer, errors, slug: `${group}/${rest.join('-')}` };
}

const page = (title, description, sidebar, parts, more = []) =>
  [
    '---',
    `title: ${JSON.stringify(title)}`,
    `description: ${JSON.stringify(description)}`,
    'sidebar:',
    ...Object.entries(sidebar).map(([key, value]) => `  ${key}: ${JSON.stringify(value)}`),
    ...more,
    '---',
    '',
    `${parts.filter(Boolean).join('\n\n')}\n`,
  ].join('\n');

function index({ info, servers }, operations) {
  const rows = operations.map(({ name, slug, method, path, says }) => [
    `[\`${name}\`](/reference/${slug}/)`,
    `\`${method} ${path}\``,
    prose(name, says.summary),
  ]);
  const [server, ...others] = servers ?? [];
  const address = server?.variables?.address;
  if (!address || others.length) fail('the document', 'does not name one server with an `address`');
  known('the server', server, ['url', 'description', 'variables']);
  // The words of LOOPBACK are true for this one. HTTPS, on another interface, needs others.
  if (server.url !== 'http://{address}') fail('the server', `is at ${server.url}`);
  known('the server', server.variables, ['address']);
  known('the address of the server', address, ['default', 'description']);
  known('info', info, ['title', 'version', 'description', 'license']);
  known('the licence', info.license, ['name', 'identifier']);
  if (info.license.identifier !== info.license.name) fail('the licence', 'has a name of its own');
  return page('API reference', `Every operation of the API of the ${info.title}.`, { label: 'Overview', order: 0 }, [
    'These pages list every operation, error and type of the API. They are made from the description of the API that '
      + 'the node is built and tested with.',
    prose('info', info.description),
    caution(`There is no sign-in yet, so the API is for the simulated building and not for a real one. ${LOOPBACK}`),
    '## Operations',
    table('the overview', ['Operation', 'Request', 'What it does'], rows),
    '## Use the description in your own tools',
    'The description is one file, [openapi.json](/openapi.json), in the OpenAPI 3.1 format. API clients can import it, '
      + 'and generators make a client library from it.',
    table('the overview', ['In the file', 'Value', 'What it is'], [
      ['Version', `\`${info.version}\``, 'The version of the API.'],
      ['Server', `\`${server.url}\``, prose('the server', server.description)],
      ['`address`', `\`${address.default}\``, `${prose('the address of the server', address.description)} Set it in your tool, on the machine of the node.`],
      ['Licence', info.license.name, 'The licence of the file.'],
    ]),
    'OpenAPI 3.1 has no place for the messages of an event stream. The file names their types under `x-messages`, which '
      + 'most tools leave out. [`stream.follow`](/reference/stream/follow/) lists them.',
  ]);
}

const LOOPBACK = 'It listens on loopback, which only programs on the same machine can reach.';
const caution = (text) => `:::caution[For the simulator only]\n${text}\n:::`;

function operationPage({ name, method, path, says, answer, errors }, isAlways, order, operations) {
  const effect = {
    read: 'It changes nothing, in the node or on a device.',
    change: '**It changes something in the node or on a device.**',
  }[says['x-effect']];
  if (!effect) fail(name, `has the effect "${says['x-effect']}"`);
  const own = errors.filter((error) => !isAlways(error));
  const examples = own.filter(({ example }) => example !== undefined);
  // The names of other operations lead to their pages.
  const description = operations.reduce(
    (text, other) => (other.name === name ? text : text.replaceAll(`\`${other.name}\``, `[$&](/reference/${other.slug}/)`)),
    prose(name, says.description, '\n'),
  );
  return page(says.summary, `The operation ${name} of the API: ${method} ${path}`, { label: name, order }, [
    fence('http', `${method} ${path}`),
    effect,
    says['x-effect'] === 'change' && caution(
      'There is no sign-in yet: any program on the machine of the node can send this. The API is for the simulated '
        + 'building and not for a real one. [Command a point and release it](/api/command-a-point/) takes you through it.',
    ),
    description,
    says.parameters.length && '## Parameters',
    says.parameters.length && table(name, ['Name', 'Where', 'Type', 'What it is'], says.parameters.map(parameter)),
    ...body(name, says.requestBody),
    '## Answer',
    answer.description !== says.summary && prose(`${name} 200`, answer.description),
    ...content(`${name} 200`, answer.content),
    '## Errors',
    'An error is a [`Problem`](/reference/types/#problem). Any request can also fail for the '
      + '[reasons that all operations share](/reference/errors/#any-request).',
    own.length && table(name, ['Status', 'Code', 'What it means'], own.map(errorRow)),
    ...examples.map(({ code, example }) => details(`Example of <code>${code}</code>`, example)),
  ]);
}

const errorRow = ({ status, code, title }) => [status, `\`${code}\``, prose(`the error ${code}`, title)];

function parameter({ name, in: place, required, description, schema, ...more }) {
  known(`the parameter ${name}`, more, []);
  const words = [required ? '' : 'Optional.', prose(`the parameter ${name}`, description)].filter(Boolean).join(' ');
  return [`\`${name}\``, place, type(`the parameter ${name}`, schema), words];
}

function body(name, requestBody) {
  if (!requestBody) return [];
  known(`${name}, its body,`, requestBody, ['required', 'content']);
  if (requestBody.required !== true) fail(`${name}, its body,`, 'can be left out');
  return ['## Body', ...content(`${name}, its body,`, requestBody.content)];
}

/** The one kind of content that a body or an answer has. */
function content(where, kinds) {
  const [[mediaType, kind], ...others] = Object.entries(kinds);
  if (others.length) fail(where, 'has more than one media type');
  known(where, kind, ['schema', 'example', 'x-messages']);
  const messages = Object.entries(kind['x-messages'] ?? {});
  const is = type(where, kind.schema);
  if (messages.length && is !== 'string') fail(where, 'has messages in something else than text');
  return [
    messages.length
      ? `A stream of messages, as \`${mediaType}\`. The JSON in the \`data\` line of each has the type of its \`event\`:`
      : `${is}, as \`${mediaType}\`.`,
    messages.length && table(where, ['`event`', 'Type of `data`'], messages.map(([event, schema]) => [`\`${event}\``, type(event, schema)])),
    kind.example !== undefined && details('Example', kind.example),
  ];
}

function errorsPage(operations, always, others) {
  const codes = new Map();
  for (const { name, errors } of operations) {
    for (const error of errors) {
      const { status, title } = codes.get(error.code) ?? error;
      if (status !== error.status || title !== error.title) fail(`${name} ${error.status}`, `gives \`${error.code}\` a second meaning`);
      codes.set(error.code, error);
    }
  }
  const rest = [...codes.values()].filter(({ code }) => !always.some((error) => error.code === code));
  rest.sort((a, b) => a.status - b.status);
  // An operation's page has the examples of its own codes only.
  const examples = operations.flatMap(({ name, errors }) =>
    errors
      .filter(({ code, example }) => example !== undefined && always.some((error) => error.code === code))
      .map(({ code, example }) => details(`Example of <code>${code}</code>, from <code>${name}</code>`, example)),
  );
  const head = ['Status', 'Code', 'What it means'];
  return page('Error codes', 'Every error code of the API, with its HTTP status.', { order: 1000 }, [
    'Go by the `code` of a [`Problem`](/reference/types/#problem), not by its status or its text. A code keeps its meaning.',
    '## Any request',
    'Every operation can answer with these.',
    table('any request', head, always.map(errorRow)),
    ...examples,
    '## Some operations',
    'The page of an operation lists those that it can answer with.',
    table('some operations', head, rest.map(errorRow)),
    others.length && '## No operation',
    others.length && 'A request gets one of these when its path or its method is not one of the API.',
    others.length && table('no operation', head, others.map(errorRow)),
  ]);
}

function typesPage(schemas) {
  const parts = Object.entries(schemas).flatMap(([name, schema]) => [`## ${name}`, ...describe(name, schema)]);
  // Without this the contents beside the page would list the kinds of every type too.
  const contents = ['tableOfContents:', '  maxHeadingLevel: 2'];
  return page('Types', 'Every type in the requests and answers of the API.', { order: 1001 }, parts, contents);
}

/** What a type is, below its name. */
function describe(name, { description, ...schema }) {
  const words = description && prose(name, description, '\n');
  if (schema.type === 'object') return [words, ...fields(name, schema)];
  if (schema.enum) {
    known(name, schema, ['type', 'enum']);
    if (schema.type !== 'string') fail(name, `is a choice of the type "${schema.type}"`);
    return [words, `One of ${schema.enum.map((value) => `\`${value}\``).join(', ')}.`];
  }
  if (!schema.oneOf) fail(name, 'is neither an object nor a choice');
  known(name, schema, ['oneOf']);
  if (schema.oneOf.every((kind) => kind.type === 'string')) {
    const rows = schema.oneOf.flatMap(({ const: value, enum: values, description: means, ...more }) => {
      known(name, more, ['type']);
      if (value === undefined && !values?.length) fail(name, 'has a kind that names no value');
      return (values ?? [value]).map((word) => [`\`${word}\``, prose(`${name}, its ${word},`, means ?? '')]);
    });
    return [words, table(name, ['Value', 'What it means'], rows)];
  }
  const kinds = schema.oneOf.flatMap(({ description: means, ...kind }) => {
    if (kind.type !== 'object') fail(name, 'has a kind that is no object');
    const [mark] = Object.entries(kind.properties).filter(([, field]) => 'const' in field);
    if (mark) type(`${name}.${mark[0]}`, mark[1]);
    if (mark && !kind.required?.includes(mark[0])) fail(name, `can leave out the \`${mark[0]}\` that tells its kinds apart`);
    const title = mark ? `\`${mark[0]}\` is \`${mark[1].const}\`` : `With \`${kind.required.join('` and `')}\``;
    return [`**${title}**${means ? `: ${prose(name, means)}` : ''}`, ...fields(name, kind, mark?.[0])];
  });
  return [words, ...kinds];
}

/** The fields of an object as a table, without the one that `mark` names. */
function fields(name, schema, mark) {
  known(name, schema, ['type', 'properties', 'required', 'additionalProperties']);
  if (schema.additionalProperties) fail(name, 'takes fields of any name');
  for (const field of schema.required ?? []) if (!(field in schema.properties)) fail(name, `needs a \`${field}\` that it does not have`);
  const rows = Object.entries(schema.properties)
    .filter(([field]) => field !== mark)
    .map(([field, { description, ...is }]) => {
      const optional = schema.required?.includes(field) ? '' : 'Optional.';
      const words = [optional, prose(`${name}.${field}`, description ?? '')].filter(Boolean).join(' ');
      return [`\`${field}\``, type(`${name}.${field}`, is), words];
    });
  return [
    rows.length && table(name, ['Field', 'Type', 'What it is'], rows),
    schema.additionalProperties === false && 'A field that is not named here is refused.',
  ];
}

const REFERENCE = '#/components/schemas/';
const FORMATS = { string: { 'date-time': 'time (RFC 3339)' }, number: { double: 'number' } };
const WHOLE = /^u?int(8|16|32|64)?$/;

/** A type in the cell of a table. Whoever asks writes the description, so one that is still here would be lost. */
function type(where, schema) {
  if (typeof schema !== 'object' || !Object.keys(schema).length) fail(where, 'takes any value');
  if (schema.default === null) {
    // Left out is the same as null. "Optional" says so already.
    const { default: none, ...rest } = schema;
    return type(where, rest);
  }
  if (schema.$ref) {
    known(where, schema, ['$ref']);
    const name = schema.$ref.slice(REFERENCE.length);
    return `[\`${name}\`](/reference/types/#${name.toLowerCase()})`;
  }
  if (schema.anyOf) {
    known(where, schema, ['anyOf']);
    return schema.anyOf.map((one) => type(where, one)).join(' or ');
  }
  if ('const' in schema) {
    known(where, schema, ['const', 'type']);
    if (typeof schema.const !== schema.type) fail(where, `is "${schema.const}" and of the type "${schema.type}"`);
    return `\`${schema.const}\``;
  }
  known(where, schema, ['type', 'format', 'pattern', 'items', 'minimum', 'maximum', 'default']);
  const [is, ...others] = [schema.type].flat();
  if (others.length && others.join() !== 'null') fail(where, `is of the types "${schema.type.join('", "')}"`);
  if (schema.default === '' || typeof schema.default === 'object') fail(where, 'has a default that the pages cannot show');
  const parts = [plain(where, is, schema), ...others].join(' or ');
  const bounds = [
    schema.minimum !== undefined && `at least ${schema.minimum}`,
    schema.maximum !== undefined && `at most ${schema.maximum}`,
    schema.pattern !== undefined && `like \`${schema.pattern}\``,
    schema.default !== undefined && `\`${schema.default}\` when left out`,
  ];
  return [parts, ...bounds.filter(Boolean)].join(', ');
}

function plain(where, is, { format, items }) {
  if (items && is !== 'array') fail(where, 'has `items` and is no list');
  if (is === 'array' && !format) return `list of ${type(where, items)}`;
  if (is === 'integer' && (!format || WHOLE.test(format))) return 'whole number';
  if (format) return FORMATS[is]?.[format] ?? fail(where, `has the format "${format}"`);
  if (['string', 'number', 'boolean', 'null'].includes(is)) return is;
  return fail(where, `is of the type "${is}"`);
}

/**
 * The words of the document as Markdown. Outside backticks a `<` is a character and begins no element. A
 * link goes to another site. Any other is one of the Rust source, such as [`Claim`], which leads nowhere here.
 */
function prose(where, text, lines = ' ') {
  const bare = text.replaceAll(/`[^`]*`/g, '`').replaceAll(/\[[^\]]*\]\(https:\/\/[^\s)]+\)/g, '');
  const [link] = /\[[^\]]*\][([]|\[(`|[a-z_][\w:]*(\(\)|!)?)\]/i.exec(bare) ?? [];
  if (link) fail(where, `has a link to the source in "${text}"`);
  return text
    .split(/(`[^`]*`)/)
    .map((part, at) => (at % 2 ? part : part.replaceAll('<', '&lt;')))
    .join('')
    .replaceAll('\n\n', lines === '\n' ? '\n\n' : '<br><br>')
    .replaceAll('\n', lines);
}

function row(where, cells) {
  // A cell cannot show a backslash before a bar: Markdown takes the two for the bar.
  for (const text of cells) if (text.includes('\\|')) fail(where, `has a \`\\|\` for a table in "${text}"`);
  return `| ${cells.map((text) => text.replaceAll('|', '\\|')).join(' | ')} |`;
}

/** A table, without its last column when no row has words there. */
function table(where, head, rows) {
  if (rows.every((cells) => !cells.at(-1))) {
    return table(where, head.slice(0, -1), rows.map((cells) => cells.slice(0, -1)));
  }
  return [head, head.map(() => '---'), ...rows].map((cells) => row(where, cells)).join('\n');
}

const fence = (language, text) => `\`\`\`${language}\n${text}\n\`\`\``;

/** An example, folded away. */
function details(summary, example) {
  const block =
    typeof example === 'string' ? fence('text', example.trimEnd()) : fence('json', JSON.stringify(example, null, 2));
  return `<details>\n<summary>${summary}</summary>\n\n${block}\n\n</details>`;
}
