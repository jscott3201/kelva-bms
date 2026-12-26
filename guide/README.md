# Kelva user guide

The user guide for the Kelva site node, built with [Astro Starlight](https://starlight.astro.build).
One source is meant to build for two places: the node binary at `/help/`, so help works on a site
with no internet, and GitHub Pages at `/kelva-bms/`. Only the base path differs
(`GUIDE_BASE=/kelva-bms/` for Pages). The node does not serve the guide yet.

The workflow [`guide-pages.yml`](../.github/workflows/guide-pages.yml) publishes the guide at
<https://jscott3201.github.io/kelva-bms/>. Until v0.2.0 it starts by itself after a merge into `development`
that changes the guide, or what builds it, because `main` still holds the guide of v0.1. From v0.2.0 on the
lead starts it by hand, from `main`, as a step of a release ([`docs/release.md`](../docs/release.md), step 6).

A banner on every page says that nothing is released yet (`src/content.config.ts`). A page that sets a
`banner` of its own loses it, so repeat the notice there.

## What goes in the guide

Five sections, one per surface. A section appears in the sidebar when its first page lands.

| Section | Reader | Covers |
| --- | --- | --- |
| Product | Everyone | What Kelva is, and the concepts a person must hold (points, command levels, alarms and cases, site revisions, AI on or off). |
| Use | Facility operator | Day-to-day tasks in the workspace. |
| Configure | Integrator | Install, connect drivers, build the site model, commission, back up; the settings reference. |
| Develop | Contributor | Build from source, run the bench, project layout, write a driver, contribute. |
| API | Developer and agent | Sign-in and permissions, the operations reference, the event stream, the MCP route. |

Design rationale, research and decision history stay in Linear and `docs/design/`. The guide says
what Kelva does now, not why it was designed that way.

## Writing rules

1. **One page, one question.** The title is the task or the question ("Acknowledge an alarm"), not
   a feature name.
2. **Answer first.** The first sentence says what the page lets you do, or what the answer is.
3. **Steps are numbered and start with a verb.** One action per step. Name the screen label in
   bold, exactly as the product shows it.
4. **Short sentences.** Under 25 words, paragraphs of three sentences at most, plain words,
   sentence-case headings.
5. **Say what changes in the building.** A step that writes to equipment states what it commands,
   at which level, and how to undo it.
6. **Every AI feature has its manual path on the same page.** The AI way is the second section,
   never the only one.
7. **Concepts are explained once,** on their Product page, and linked from everywhere else.
8. **Reference is generated.** API operations and settings come from the OpenAPI file and the
   settings register, never retyped ("The reference of the API" and "The list of the settings", below).
9. **No internals, no history.** The guide says what Kelva does now.
10. **Units and defaults always.** Every value names its unit, its default and its allowed range.
11. **No site data.** A page is the same on every node: nothing from a site, its devices or its people
    gets onto it, and no script of it reads the API. The guide shares its address with the workspace,
    so this is a security rule (`docs/design/node-lifecycle-security.md`, "The guide's own content
    security policy"). For the same reason a page has no `<style>`, no frame, no video, and nothing
    loaded from another address. The build will refuse them once the node serves the guide (AIO-362).

A page is written when its feature lands, in the same pull request, never ahead of it.

## Working on it

Pages are Markdown in `src/content/docs/`, in a folder per section. Link to another page as
`/develop/build-from-source/`, starting with `/` and without the base; the build adds the base.
A link to a missing page or heading, or a relative link, fails the build.

```bash
cd guide
npm ci
npm run dev
```

The gate's web part checks and builds the guide (`bash .agents/gate.sh web`).

## The reference of the API

`scripts/reference.mjs` writes the pages under `/reference/` at each build, from
`crates/kelva-api/openapi.json`: one for each operation, one with the error codes and one with the types. They are
Markdown in `src/content/docs/reference/`, which git ignores and each build empties first, so keep nothing of your
own there. To change a sentence, change it in `crates/kelva-api`, where the document comes from.

The build stops at anything in the document that the script does not know, and names it. Then teach the script what
to write for it, so that no page leaves out a part of the API unnoticed. `npm test` checks the script: it adds, changes and
removes each part of the document, and a page has to show the difference or the build to stop. The document
itself is in the guide too, as `/openapi.json`.

## The list of the settings

The table in `src/content/docs/configure/settings.md` has a row for each setting that the node declares in
`crates/kelva-base/src/settings/register.rs`. After a change there, write two files anew, in this order:

```bash
KELVA_WRITE_SETTINGS_REGISTER=1 cargo nextest run -p kelva-base the_file_with_the_settings
python3 scripts/check-settings-reference.py --write
```

The second command writes the default, the bounds and the safer direction of each row, and adds and removes rows. It prints
the words of a row that it removes, so that you can put them back when a setting only has another name. The words
below the name of a setting are yours, and it leaves them as they are. Say there what the setting is, for somebody who
runs a building, and whether it can be changed. A new row is refused until it has them. They have no `|`, which the
command would take for the end of the cell.

The gate compares the page with the register, and names each setting that differs. It does not read sentences: when a
default changes, look for the old one on other pages too.

## The examples of the API are tested

A test of `kelva-api` reads every page in `src/content/docs/api/` (`cargo nextest run -p kelva-api guide`).
It fails when a page shows or says something that the node does not do. The failure names the page and what to
change. It gives the line too, except for a figure or a list.

- **Requests** stand in blocks of `bash`. The test sends them in their order to a node with a simulated
  building. It knows `curl` with `-H`, `-d` and `-N`, a key from `KEY=$(uuidgen)`, and a comment on a line of its
  own. Anything else fails.
- **Answers** stand in blocks of `json`, after their request. Each field that is shown has to come back in that
  place with that value. Only ages, times and the ids of claims may differ. A page can leave fields out, and can
  show a few without the outer braces. A refusal needs no request before it: `refuse` in the test's `scene.rs`
  makes the node give it.
- **Words between backticks** that look like a field, a value or a code are ones that the API has. The test does
  not notice one field in the place of another. It does when the field stands with its parent, as in `ends.at`.
- **Values and times between backticks** are sent too: each value in braces, and on a page with commands each
  time, as the end of a command.
- **Tables** under the name of a field have only words of that field. The tables of `quality`, of `event_log.is`
  and of the messages of the stream have all of them. Each row begins with `|`.
- **Lists and sentences** that give every word have to stay complete: the keys of `ask_again_with`, the reasons
  for `not_all_stored`, what a rule `says`, and `sent_to_device`.
- **Figures** are those of the code. The sentences that state them stand in `figures` in the test's `words.rs`.
  Change them there when you write one in other words, and add a new one, because the test does not notice it.

To keep a block out, put a comment with the reason on the line before it:

```markdown
<!-- untested: needs a disk that is full -->
```

## Look

`src/styles/kelva.css` maps the Kelva design system's tokens (colours for the light and dark
themes, high contrast for the light theme, IBM Plex Sans and Mono) onto Starlight's variables, so the guide looks like the
workspace it explains. The fonts in `src/fonts/` are under the SIL Open Font License
(`src/fonts/OFL.txt`).

The logo is three blocks, the controllers a building already has, and a blue chevron beside them, Kelva.
`src/assets/` has it for a light and a dark ground, and an icon for each section in the sidebar. The icons
for the browser's tab are `public/favicon.svg` and `public/favicon.ico`; `web/public/` has the same two
for the workspace, whose header draws the logo itself (`web/src/Logo.tsx`). `docs/images/` has the banners of
the repository's README and `link-preview.png`, the picture for a shared link, which is set by hand in the
repository's settings on GitHub: upload it there again when it changes.

- Keep the space of one block clear around the logo, and show it at least 20 px high. The minimum does not
  apply inside a picture that scales as a whole, such as the README's banner.
- Do not recolour, turn or stretch it, or close the gap between the blocks and the chevron.
- The icons for the tab are the exception: they are the mark alone and fill the square, and the `.ico` is
  white on a blue tile, because it cannot follow the theme.
- In a sentence the name is "Kelva". Where a page or a document first names it for a reader from outside,
  "Kelva BMS" is right too.
- These icons are for the guide. The workspace has line icons, because a filled square there marks a
  Critical alarm.
