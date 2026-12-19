# Kelva user guide

The user guide for the Kelva site node, built with [Astro Starlight](https://starlight.astro.build).
One source is meant to build for two places: the node binary at `/help/`, so help works on a site
with no internet, and GitHub Pages at `/kelva/`, published from `main` at a release. Only the base
path differs (`GUIDE_BASE=/kelva/` for Pages). Neither is wired yet: the node does not serve the
guide, and no workflow publishes it.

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
   config schema, never retyped.
9. **No internals, no history.** The guide says what Kelva does now.
10. **Units and defaults always.** Every value names its unit, its default and its allowed range.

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

## Look

`src/styles/kelva.css` maps the Kelva design system's tokens (colours for the light and dark
themes, high contrast for the light theme, IBM Plex Sans and Mono) onto Starlight's variables, so the guide looks like the
workspace it explains. The fonts in `src/fonts/` are under the SIL Open Font License
(`src/fonts/OFL.txt`).
