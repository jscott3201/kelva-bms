# Kelva design note: operator workspace (AIO-175)

Exported on 2026-12-19 from the accepted note. This file is now the source: amend it by pull request. Diagrams were not exported; a line in italics marks where each one stands in the original.

Status: accepted by the owner on 2026-12-19, with all six owner questions answered as recommended. Design only; nothing is built or measured. The build issues are listed under the follow-up issues.

**Amended by [remote-administration.md](remote-administration.md) (AIO-560, owner, 2026-12-20).** The administration page lists open sessions with origin and road, and open access windows, where an administrator ends them. A remote session banner is a site setting, off by default. Where this note says a session came “through the site link”, read “remote”.

**Amended by [device-onboarding.md](device-onboarding.md) (AIO-871, owner and design lead, 2026-12-21).** The Drivers pages follow four rules from that note: the scan page states it sends no writes, with its budget, expected time and a stop; profile matches show as a count with the exceptions one at a time; the enable summary shows poll load, history growth and each point's recording policy; the publish plan shows each changed network's request rate against its budget, warns from 85 % and is refused above 100 % ([driver-model.md](driver-model.md), “Requests, budgets and time”); until network settings become editable in v0.7 Diagnose, each network's page under Drivers shows them read-only with where each is set. A point with no accepted owner has no generated page: it shows on its device page and in Drivers > Unplaced. The device page carries the onboarding strip from v0.5.1 Faults.

**Amended on 2026-12-21 (owner, AIO-612).** The frame has one left rail, and the section sets what it holds: the place tree in Operations and Site summary, the section's own tree in Drivers, Model, Sequences and Settings. “The shell” also states what the side panel may cover, and what the header, the tabs and the page head do as the window narrows.

**Amended on 2026-12-21 (owner; AIO-240, AIO-946, AIO-947, AIO-948).** The site summary also serves the facility manager. It opens with a plain status sentence and a short “needs you” list, lists the faults fixed and verified, and from v0.9 the times per company; a closed month is stored as one report and can be sent by email ([notifications-escalation.md](notifications-escalation.md), “The monthly site summary”). The summary arrives at v0.8.1 Operate, not v0.6 Command (design lead, 2026-12-21, to match its issue).

**Amended by [command-authority.md](command-authority.md) (AIO-780, owner, 2026-12-20; corrected 2026-12-21, AIO-820).** The “who is in control” badge shows what the point’s priority array has in control, field schedules and the relinquish default included; levels are listed in command authority’s rank order; the Stop automation sheet lists Request claims and points held by their behaviour on loss, and there is no hold-on-stop flag.

**Amended on 2026-12-21 (owner).** Administration gains a Security tab at v0.11.2 Harden (“The Security page” below), and the new built-in roles Security administrator, Owner and Analyst see the workspaces their rights allow ([settings-and-rights.md](settings-and-rights.md)).

**Amended on 2026-12-21 (owner, building operator review).** Open fault cases join the attention list at v0.8.1 Operate, not v0.10 (AIO-100, AIO-959). Five items the operator’s day review of 2026-12-19 asked for now have a place here: equipment summary tables (AIO-938), the shelve and out of service screens (AIO-939), favourites (AIO-484), an office alarm screen, still to be designed (AIO-940), and the “How it is meant to run” tab (AIO-941). A person may approve some proposals on a phone (AIO-243), and every page head has a help link (AIO-612). Operators first use the workspace at the pilot. *Amended 2026-12-23:* the owner took the pilot out of the plan (AIO-1137); at v0.12 a person works through an operator’s day on the simulated site (design lead), and a building’s own staff first use it at a first real site. The screen inventory follows the milestones Linear holds. The bounds around these items (sort rules, caps, addresses, what a count says before the node can count it) are design lead calls of the same day.

**Amended on 2026-12-21 (owner, AIO-935).** A phone keeps what a person typed and has not yet sent, and nothing else, so a dropped signal does not lose it. Building data is still never stored on a phone, and no command ever waits there (“Unsent input on a phone”).

**Amended on 2026-12-21 (owner, AIO-945).** A technician's service visit gets one page at v0.9 Notify, “My visit”: my jobs, what I still hold, my notes and photos, and Finish visit, which makes the visit report.

**Amended on 2026-12-21 (owner, AIO-924).** From v0.8.1 a person can issue a findings report on chosen fault cases ([fault-detection.md](fault-detection.md), “The findings report”). The report shape gains a statement, blocks and a self-contained HTML file for the kinds that ask for one (“One report view”).

**Amended on 2026-12-22 (design lead; AIO-1066).** A person may pick a PDF and use one of its pages as the floor plan picture, from v0.8.1. The PDF opens in a sealed frame and never reaches the node. In a browser that does not keep that frame apart from the page, no PDF is opened and the person uploads a picture (owner, 2026-12-22; “A page of a PDF as the picture”).

**Amended on 2026-12-24 (owner; AIO-100, AIO-959, AIO-1251, AIO-1252, AIO-1162).** Open fault cases join the attention list and Now at v0.5.2 Install, no longer v0.8.1, and a small comfort call log arrives with them, so the operator of the first installed node has one list from the first day. The answer of 2026-12-21 (v0.8) was given before that install was planned. One scripted operator’s day is played by the closing tests of v0.5.2, v0.6, v0.8.1, v0.9, v0.11 and v0.12, from v0.11 with the assistant off and on ([simulation-bench.md](simulation-bench.md), “The operator’s day”).

**Amended by [equipment-views.md](equipment-views.md) (AIO-242, AIO-776, 2026-12-22; the owner decided on 3D and its release, the design lead the rules).** The generated picture on an equipment page is built from part definitions keyed by Brick class, each with a flat symbol and a 3D shape. The live 3D view comes at v0.10 Sequences with the flat drawing as its fallback, if the tablet test at v0.7 Diagnose passes. That note settles what a reading may move, colour or stop.

**Amended on 2026-12-27 (owner, AIO-773).** The workspace has two modes, Building and Engineering, in place of the four workspaces Operations, Engineering, Administration and Site summary. Building is for the people who run the place: it holds the pages of Operations and the site summary, listed in the rail under the building. Engineering is for the people who build and tune the system: it holds the pages of Engineering and Administration. Both modes open the same thing at the same address. The release in which each page arrives does not change. The details in “The shell” are design lead calls of the same day. The toolbox state in which a person writes to controllers, called engineering mode until now, is named Toolbox write mode (design lead), so that nobody takes the Engineering mode of the workspace for leave to write. Where a decision above names a workspace or a tab, read its place in “Where each page lives”.

## Summary

The operator workspace is one web application, served by the node, that shows the building by place and puts what needs a person first. It is built from six shared parts that every screen reuses (the shell, the point display, the “why” panel, the attention list, the trend view and the report view), so a value, an alarm or a report looks and behaves the same everywhere. Engineering mode (AIO-176) builds on the same shell and parts.

- **Organised by place.** Site, building, floor or space, equipment, point, taken from the site model’s typed tables. Alarms, cases, overrides, schedules and trends are lists that follow the place you are looking at.
- **A Now page as home.** The state of both stop switches, one “needs you” list that merges the attention list with every other item due by a time (overrides ending or past review among them), and a factual “since you were last here” summary of what changed, from the journal. With AI on, the assistant may add a labelled paragraph above the summary; the summary itself never needs a model.
- **Generated pages, no drawing.** Equipment, space and system pages are generated from the site model by class, using point roles to group values. Simple floor plans are an uploaded image with points placed on it and coloured by value. A drawn graphics editor comes after the first release, as decided.
- **One point display.** Value, unit, quality, age and who is in control, the same at every size. A value is never shown as live unless the stream has confirmed it.
- **One “why is this value” panel.** It joins the claim in control and those it shadows (AIO-15), the sequence’s frame and logic (AIO-31) and the equipment timeline (AIO-56).
- **One report view.** Every report is a document the node builds, shown as tables with units, exported as JSON or CSV. The alarm, coverage, trial, divergence and handover reports all use it.
- **Phone is the same workspace.** Responsive pages for the technician at the unit, installable to a home screen, with no offline building data.
- **Safe by construction in the browser.** Writes always show the node’s plan first and never update optimistically. Device text is plain text. Both stop switches are on every page.

The workspace is an API client with no private route (AIO-18). Every page reads through the generated TypeScript client and the event stream, so anything a person sees, a script or an agent can read the same way.

## Scope and what is already settled

This note covers feature set FS-15 (AIO-37): what the operator, the technician and the owner look at every day. It ties together the screens that accepted notes already named, and settles the parts nobody owned: navigation and search, generated pages, the point display, the “why” panel, the Now page, the site summary and audit reader, the phone layout, the report view, display of units, language and time, and accessibility. It also carries the short alarm list design that AIO-95 asked for.

Out of scope, with the owner: import beyond scan, review and enable, binding, deployment, point checkout, bulk edit and the sequence editor (AIO-176); first boot, sign-in hardening, certificates and the update screens (AIO-177); portfolio views and cross-site scorecards (reserved for a portfolio service); PDF and scheduled reports (FS-16, Next).

| Settled elsewhere | What it means here |
| --- | --- |
| React 19 with Vite, TypeScript, served from the node binary (platform outline, owner decision 2026-12-18) | One single-page application in `web/`, built into the release; no CDN and no font or script from the internet, so an air-gapped site works the same |
| The workspace is an API client with no private route; HTTP and JSON, one event stream, plan then commit (AIO-18) | Every read and write goes through the generated TypeScript client; live values come from the stream; every write shows the node’s plan first |
| First release graphics: pages generated from the site model plus simple floor plans; drawn editor later (owner decision 2026-12-19, AIO-175) | No drawing tool in v1. Page layouts are templates by class shipped with the node; floor plans are an image with placed points |
| Named levels Emergency, Operator, Demand, Agent, Request, Sequence, Schedule, in command authority’s rank order; Request at slot 13 (AIO-15, owner decision 2026-12-19 on AIO-159) | The “who is in control” badge shows what the point’s priority array has in control (command-authority.md, “One priority array for every point”) |
| Override register; overrides need a reason and an end date, default 4 hours (AIO-15) | One override dialog and one register page, reached from any point |
| Two stop switches on every local page; Stop agents removes agent-made schedule one-offs at once (AIO-15, AIO-183) | Both controls sit in the shell header; each says what it will undo before it is pressed |
| One attention list over alarms and fault cases, two kinds of record (AIO-10, AIO-16) | The attention list is the operator’s working list and the centre of the Now page |
| Alarm list order, always-visible counts for shelved, suppressed and out of service (AIO-10) | Folded in below as the design AIO-95 asked for |
| Saved trend views, chart styling and comparison layouts belong to FS-15 (AIO-55) | Designed below; history guarantees the raw, aligned and rollup reads |
| Schedule editor, 14 day preview, a site timeline and an equipment timeline (AIO-56, issue AIO-107) | Reused as built in AIO-107: the site timeline is what Schedules opens on, and the equipment timeline is one tab of the “why” panel |
| Read-only live logic view and output trace (AIO-31) | The logic tab of the “why” panel, drawn by the shared graph canvas in live mode ([graph-views.md](graph-views.md)); the panel also gains a Lineage tab at v0.8.1 (who reads and who writes the point, AIO-880) |
| Built-in roles; the workspace hides what a person may not do, the node always checks (AIO-17) | Pages adapt to the role; nothing here is a permission check |
| Site setting “units of display” and one IANA time zone per site (AIO-17, AIO-56) | The default for every person on the site |
| AI is off by default; every AI feature has a manual path; AI output is labelled; proposals look like diffs; no dead ends (AI-optional note, AIO-6) | The assistant panel, the proposals inbox and the Now page follow these rules |
| Agents may not acknowledge or shelve; only people promote, accept and approve (AIO-10, AIO-18, AIO-31) | No such action is ever offered to an agent session or rendered inside the assistant panel |

## How the workspace is organised

The workspace is organised by place, with services as lists that follow the place (decided by the owner on 2026-12-19, question 1). An operator thinks “the third floor is warm” before “I have an alarm”; a technician stands at a unit. The device and component tree of a building management system is the engineer’s view and belongs in Engineering mode.

### The shell

Every page sits in one frame with four fixed parts.

| Part | What it holds |
| --- | --- |
| Header | The Kelva logo; site name and node state; the mode switch; the search box; the attention counter by priority; the two stop switches; site time with zone; the person, their role and sign-out. In both modes, while they apply: the draft the person has open with its count of changes, and “Toolbox write mode is on” with its button to turn it off. A red band below the header on every page while a stop switch is tripped, or while the page is not live |
| Left rail | One navigation at a time, set by the mode (“One left rail” below): the building and the lists in Building, one tree in Engineering. Collapsible to a strip of icons; on a phone it becomes a drawer |
| Main area | One line with the path and the views of the open thing, then the page |
| Side panel (right) | The “why is this value” panel, an alarm or case detail, a settings sheet, or the assistant. Closed by default; one at a time, so opening one replaces the other. From 1280 pixels it sits beside the main area and covers nothing; below that it lies over part of the main area, within the limits in “What the side panel may cover” below |

**Two modes** (AIO-773, v0.5.1 Faults). The owner decided on 2026-12-27 that there are two, what each is for, what each rail holds, that both open the same thing at the same address and that a switch keeps what is open. The rest of this part is the design lead's, of the same day. The two are ways to look at one building, not two applications:

| Part | Building | Engineering |
| --- | --- | --- |
| For | Operator, technician, facility manager, owner, energy manager | Controls engineer, commissioning and fault rule work, administrator, security administrator |
| Rail | The building by floor, then the lists people work from | One tree with a filter and pins, arranged by building, by network or by logic |
| A unit's views | Overview, Trend, Schedule, History, How it is meant to run | Overview, Values, Logic, Links, History, Changes, Logs, How it is meant to run |
| Middle of a page | What is wrong in one sentence, a picture, what to do next | Dense tables and logic sheets, with many rows chosen and edited together |
| Side panel | Opens for a detail | Shows what is chosen: its value, who asks for it, where it comes from and what uses it |
| Below the page | Nothing | The values a person chose to watch, which stay in sight while they move |
| A change | An act with a plan, an end time and a name, such as an override | The same acts, and changes to the site's configuration, which go into a draft. The Energy page is the one page of Building that writes into a draft, when a person accepts a meter fact ([metering-energy-emissions.md](metering-energy-emissions.md), “The energy pages”) |

What the modes share: the header's safety parts (attention counter, both stop switches, the status band), search, the point display, the “why” panel, status colours, every address and every right. A mode is not a permission: the node checks each act the same way in both, and nothing in either mode is a write that goes around the plan.

**Where each part of a unit's page is.** The page is one set of parts, and the mode decides which view holds each. The views stand in one line above the page, always in the order given, and one that has not arrived is not shown.

| Part | In Building | In Engineering | Arrival |
| --- | --- | --- | --- |
| State, the picture or the key values, what runs on it, what feeds it and what it feeds, its documents | Overview | Overview | v0.5 Watch, each part with its release (“Page kinds”) |
| Attention: its alarms, open cases and overrides | Overview, above the picture | Overview | v0.5 Watch |
| Points: every point | Overview: the key values by role, then “Other points”, so that none is left out; from v0.10, for a unit that has parts to draw, every part and point under the picture | Values, as a table | v0.5 Watch, the list under the picture v0.10 Sequences; Values v0.5.1 Faults (AIO-1341) |
| Trend | Trend | History | v0.5 Watch |
| Schedule that governs it | Schedule | Overview, with a link to Schedules | v0.8 Schedules |
| Timeline | History | History | v0.8 Schedules |
| Changes: its journal entries, for anyone with Read | History, under the timeline | Changes | v0.5 Watch in Building; v0.5.1 Faults in Engineering (AIO-1341) |
| How it is meant to run, for every class | A view of that name | A view of that name | v0.10.1 Engineer |
| Logic: the programs and fault rules on it | The “why” panel's Logic tab | Logic | v0.7 Diagnose for fault rules (AIO-879); v0.10 Sequences for programs (AIO-241) |
| Links: what each input is bound to | The “why” panel, point by point: the Source tab for what a sensor feeds, and from v0.8.1 the Lineage tab | Links | v0.5 Watch in Building; v0.7.1 Commission in Engineering (AIO-250) |
| Logs | Not shown | Logs | v0.7 Diagnose (AIO-803) |

The owner's tabs of 2026-12-20 (AIO-242: points, trend, timeline, attention and changes) are all there. What changes is their place: one row of views at the top, not tabs under the picture (owner, 2026-12-27, AIO-242). Before v0.8, History in Building holds the changes alone.

**Not in a release yet.** Three details of the boards have no release and no issue, and nothing here waits for them: the sentence that says what is wrong, the strip of watched values, and a number key for each view. Until they have an issue the build leaves them out. A key made of one character must have a switch in the personal preferences that turns it off (WCAG 2.2, 2.1.4).

- **The switch keeps what is open.** The same thing opens in the other mode, at the same place, with the side panel kept while the person may read its subject. The view is the nearest one, and going there and back ends where it began. To Engineering, Trend goes to History, History to Changes and Schedule to Overview. Back, History goes to Trend and Changes to History; Values, Logic, Links and Logs go to Overview. Overview and How it is meant to run stay. Only Schedule comes back to Overview. A page that only one mode has, such as a network, opens the other mode's first page instead.
- **Toolbox write mode is something else.** The switch neither starts nor ends Toolbox write mode ([remote-administration.md](remote-administration.md), “Toolbox write mode”). While it is on, the header says so in both modes, at every width, with a button that turns it off, so a person who goes to Building never believes that they have left it.
- **Who sees it.** A person for whom Engineering has at least one page, a page they may only read included. Viewer and Operator have none and see no switch. Technician has Drivers, and with their releases Diagnostics and Readiness. Administrator has every page. Engineer has each page whose right it holds, so not Audit or Security. Analyst, Auditor, Security administrator and Owner have the pages under “What the narrower roles see”. A role that the site defines has the pages whose own right it holds. Reading alone gives no page of Engineering, although the node answers the same reads: a page is for a kind of work. A fault rule or a case opened by its link is a thing, not a page of a mode, and opens for anyone who may read it.
- **When rights change while a page is open.** The node checks every read and act, so the next one is refused. The page then says that the person may no longer open it and offers the first page they still have. A mode with no page left goes with its switch.
- **Links.** An address names the thing, never the mode. A link opens in the mode the reader used last, which is a layout choice and kept like the others (“Where a person’s display choices are kept”). If only the other mode has that page and the reader may use it, the page opens there and the switch shows it.
- **On a phone** both modes are the same responsive pages (“Phone layout for the technician”), and a logic sheet is read there, not edited.

**One left rail** (owner decisions of 2026-12-21, AIO-612, and 2026-12-27, AIO-773). The frame has one left navigation at a time, and no page draws a second navigation column beside it.

- **In Building** the rail opens with the person's first page. Under it is the building: site, buildings, floors and spaces, equipment, each with a mark where something needs a person, and a toggle that swaps it for the systems view (equipment groups and what feeds what). Under that are the lists, in three groups: what needs looking after, what has happened, and, from v0.11, what is proposed. A list keeps the place a person has chosen as a filter chip in the page head.
- **In Engineering** the rail is one tree with three arrangements of the same things. *Building* arranges them by place, *Network* by driver, network and device, *Logic* by program and fault rule. A filter over the tree finds a name, an address or an instance, and live values show on the leaves. The tree always shows the open thing, and changing the arrangement keeps it where that arrangement has it. The tree's first row is the site. It opens into the groups of “Where each page lives” that begin with “Site”, a group into its pages, Settings into the groups of settings and Model into its parts, so they need no second column. While one of these is open, the line above the page has the other pages of its group.

A place rail on every page with a second tree beside it was drawn and set aside: with a settings sheet open it left a device table 536 CSS pixels of a 1440 pixel window, and 376 of 1280.

**The path** (design lead, 2026-12-27). The line above the page names the open thing from the site down. Each step opens its neighbours, so a person goes from one air handler to the next and keeps the view they were in.

The rail collapses to a strip of icons with tooltips, 56 CSS pixels wide, by a button or a key. The choice is kept per person and per mode; below 1100 pixels the rail starts collapsed.

**Favourites** (AIO-484, v0.8.1). A person pins places, equipment, points and saved views, at most 50, in their own order. They are kept by id, so a rename keeps the pin. They show as a group at the top of the rail in both modes, where Engineering calls them pins, and the search box lists them before anything is typed, on every page. In the 56 pixel strip the group is one star icon that opens the list; in the phone drawer it is the first group. A favourite whose subject is gone, or that the person may no longer read, leaves the list with one notice that does not name it.

**Where a person’s display choices are kept.** Units, locale and clock format are personal settings: the node holds them from v0.4 ([settings-and-rights.md](settings-and-rights.md), AIO-552), and until the preferences page arrives at v0.8.1 (AIO-557) a person changes them with `kelva settings`. Layout choices, which change no figure (the rail’s state, the simple or detailed view per page kind, the theme), are kept in the browser from v0.5, under the person’s id, and hold no building data. At v0.8.1 they move to the node with favourites and saved trend views (AIO-484), so they follow the person to another machine. The choice between the 3D and the flat equipment picture stays in the browser, because it is about the device.

**What the side panel may cover** (design lead, 2026-12-21, AIO-612). From 1280 CSS pixels the panel sits beside the main area and covers nothing. Below 1280 it lies over the right part of the main area instead of narrowing it, so it can cover page content and the page's own controls, such as an override's release button. It never covers the header, the status band, the path and views, an open command or confirmation dialog, or the attention list. Dialogs open above the panel. Where the main area is the attention list or the “needs you” list on Now, the panel sits beside the list at every width, with the rail collapsed; where that would leave the list under 400 pixels, the detail opens as its own page with a way back to the same row. A covered control is reached by closing the panel, with its close button or Escape, and the page is then as it was. Keyboard focus never rests on a covered control: moving focus out of the panel into the part it covers closes the panel. On a phone the panel is a full-screen sheet, and the header and the status band stay above it.

**Help on every page** (owner, 2026-12-21, AIO-612, from v0.5). The page head carries a help link that opens the guide page for that screen, or the nearest guide section where the screen has no page of its own. The node serves the guide at `/help/` from v0.4 (AIO-362), so it works with no internet. The link is an icon with a label for screen readers at the right end of the one-row head, after the page’s own views; it is already as small as it gets, so it never folds. The gate fails when a screen names a guide page that does not exist (design lead; built with the link in AIO-612).

**What folds as the window narrows** (design lead, 2026-12-21, AIO-612). The site name and node state, the attention counter, the stop switches, “Toolbox write mode is on” and the status band never fold or scroll away. The rest of the header folds in a fixed order: site time moves into the person menu below 1280 pixels, and returns to the header while the page is not live; search becomes an icon that opens the search field over the header below 1180; the person's name becomes initials, the mode switch a short label and the logo its mark alone, below 1100. On a phone the logo is in the menu, not in the header. Where the whole logo would push another part out of the row, it shows its mark alone at any width. Views that do not fit move into a “More” menu from the right; the current view is always visible, their order never changes with width, and a name is never cut short. A page's head is one row: the path, the state in words, then the page's views; a second row appears only for filters and actions. The header and the page head stay in place on a long page; the second row scrolls away, and a table's column header and the draft bar stick instead. On the attention list the strip of hidden counts sticks too, above the column header.

**Where each page lives** (design lead, 2026-12-21, AIO-834; arranged by mode on 2026-12-27, AIO-773). A page has one home and one address; another page links to it rather than holding a copy. A page appears in the release named and only to a person who can use it.

| Building | Pages, in order | Arrival |
| --- | --- | --- |
| First page | Now, My visit, Site summary or Energy, by person (“Which page a person lands on”) | Now v0.5 Watch; the others with their page |
| Look after | Attention, Cases, Occupants, Overrides, Schedules, My visit | Attention v0.5 Watch; Cases v0.5.1 Faults; Occupants v0.5.2 Install with comfort calls, and requests from v0.16 Tenants; Overrides v0.6 Command; Schedules v0.8 Schedules; My visit v0.9 Notify |
| Look back | Trends, Site summary, Energy, Reports | Trends and Reports v0.5 Watch; Site summary v0.8.1 Operate; Energy v0.11.1 Energy, with the meter and energy views of [metering-energy-emissions.md](metering-energy-emissions.md), and its Savings part at v0.14 Savings ([energy-baselines.md](energy-baselines.md), AIO-1007) |
| Proposed | Proposals; Agents on a site with AI on | v0.11 Agents. Proposals is there with AI on or off, because people make proposals to each other |

| Engineering | Pages, in order | Arrival |
| --- | --- | --- |
| Site, Open work | What waits for an engineer, across the draft, the networks, the logic and the node | v0.7.1 Commission |
| Site, Checkout | Readiness, Tests, Handover | Readiness v0.7.1 Commission; Tests (functional tests) v0.10 Sequences; Handover v0.12 First release |
| Site, Model | Classification review, naming rules, and the pages that follow them (“Where the engineering screens sit”) | v0.5.1 Faults, and fills out at v0.7.1 Commission |
| Site, Site node | Node, Settings, Diagnostics, Stop switches, Security, Updates and backups, Certificates | Stop switches v0.6 Command; Diagnostics v0.7 Diagnose; Node and Settings v0.8.1 Operate; Security v0.11.2 Harden; Updates and backups v0.12 First release; Certificates v0.17 Integrate |
| Site, People | People and roles, Sessions and access windows | v0.8.1 Operate |
| Site, Changes | Drafts, Audit | Drafts v0.5.1 Faults; Audit v0.8.1 Operate |
| Network tree | Drivers | v0.5.1 Faults |
| Logic tree | Sequences | Sequences v0.10 Sequences, with the sequence editor from v0.10.1 Engineer. The tree itself comes at v0.7 Diagnose with a row for each fault rule that runs, which lists its units, and each opens its live view (AIO-879). The rules have no list page here: the coverage report is their list in Building ([fault-detection.md](fault-detection.md)) |

**Open work** (design lead, 2026-12-27, AIO-1336) is Engineering's first page from v0.7.1. It lists what waits for an engineer, in four groups: what a draft needs before it can be published; networks and devices with trouble; programs and fault rules that ask for an answer; and node conditions. A fault rule asks for one when its trial has run its length and waits for a person to make it live or stop it, or when it is live without an answer, with the reason ([fault-detection.md](fault-detection.md), “The coverage report”). Programs join at v0.10 Sequences, with a promotion that waits for a person, and at v0.10.1 Engineer with a roll out that does. Above the groups stand the same two lines as at the top of Now: a checkout run the reader is in, and from v0.9 Notify a handover sheet nobody has taken over. Each row says what it is, where, why it waits and since when, and opens the page that settles it. Beside the list are the pages the person had open last, kept in the browser as a layout choice. It holds no record of its own and acknowledges nothing. An alarm stays on Now and Attention, a fault case on Cases, and a readiness item on the readiness worklist: Open work shows the count of each and links to it.

**When each mode arrives.** Building arrives at v0.5 Watch and opens on Now. Engineering arrives at v0.5.1 Faults with Drivers (each network's scan, review and enable, AIO-232), Drafts (AIO-487) and Model with the classification review and naming rules ([device-onboarding.md](device-onboarding.md)), and opens on Drivers until Open work arrives at v0.7.1 Commission. The switch arrives with it (AIO-773); at v0.5 there is one mode, so there is no switch. Updates and backups is its own page rather than part of Node: Node shows the running parts and their state, while backups and updates are jobs with their own records, preflight and history, and the two together would pass the size of one issue. The node line on Now (last backup, update ready) opens it. Before a page exists, the same operations are reached through the API and the `kelva` tool: settings through `kelva settings` from v0.4 Serve ([settings-and-rights.md](settings-and-rights.md)), people, roles and grants through the API and, from v0.7.1, `kelva site plan` and `apply`. The one kind of site that runs before v0.12, an install of v0.5.2, only reads and keeps that build until v0.12, so its people use the tool for settings and the API for people and roles, and no release needs a page earlier.

Diagnostics holds the exchange log across every network, captures and the Logs viewer ([troubleshooting-toolbox.md](troubleshooting-toolbox.md), “The workspace”; [logging.md](logging.md), “Screens”); the device and network pages keep their own diagnostics and logs, and equipment has its Logs view. It shares only the word with the Diagnostics group of [settings-and-rights.md](settings-and-rights.md), which is a page under Settings.

What the narrower roles see:

- **Auditor.** Building as a Viewer and, in Engineering, Audit alone until Security arrives at v0.11.2 and Certificates at v0.17, which it then reads too ([certificates-and-keys.md](certificates-and-keys.md)). The audit reader's trail is on Audit and nowhere else.
- **Security administrator and Owner.** The same three pages and also People and roles and Sessions and access windows, where the only acts offered are the ones that end access, an Owner's on outside parties only. An Owner also sees Handover, to accept the handover.
- **Analyst.** Every page of Building a Viewer sees, Site summary and Energy, and in Engineering Readiness and Drafts, for fault rule work, the fault rules in the Logic tree, and Open work with the rows about those.

The site summary’s tiles open the lists they count, so the site summary holds no second attention or case list; its “needs you” list is an extract of the Now list, five rows at most, and links to it. Schedules opens on the site timeline, every site schedule as a row on one day or week axis, and a row opens the week editor ([schedules-calendars.md](schedules-calendars.md), “In the workspace”). The two timelines are named apart everywhere: the **site timeline** is what Schedules opens on, and the **equipment timeline** is the Timeline tab of the “why” panel; an equipment page’s History view shows the same equipment timeline.

**Drivers** (owner decision of 2026-12-21; AIO-232, AIO-311, AIO-869). Drivers replaces the Import page and is the one home of field communication, laid out the way integrators already work in a building management system's engineering tool: driver, then network, then device, then points. The Network arrangement of Engineering's tree (“One left rail” above) lists each compiled-in driver as its own section, its networks under it and its devices under each network; a driver that is not compiled in is not listed. The pages of a section come from that driver's manifest ([driver-model.md](driver-model.md), "The driver manifest"): its settings form from the settings schema, its tools from the diagnostic tools it declares, its device tabs (alarms, schedules, trend logs) from its capabilities, so a new protocol gains a section without new screens.

- **Driver page.** Its networks as health cards, a list of what needs an engineer (slow, offline or re-scanned devices, clock drift), what the driver can do on this site, and its tools.
- **Network page.** Discovered devices above the devices in the site model, with add and match between them, so discover, review and enable ([driver-binding.md](driver-binding.md), "Device discovery and point import") happen inside the network they belong to. Beside them a sheet of every network setting, each marked as set here or a default; the interface and local port are in the node settings file, so the sheet shows them read-only (AIO-900); and tabs for routers and BBMD, poll statistics, the network's exchange log and captures. The toolbox's health card and evidence map ([troubleshooting-toolbox.md](troubleshooting-toolbox.md), "The workspace") are this page's view, not a Diagnostics page.
- **Device page.** Every object or register with its live value, priority array, age, event state and state in the point lifecycle; every property of the selected object; the device's own settings, marked as set here or inherited; its re-scan difference and its onboarding strip.
- **Unplaced.** A page beside the driver list: every enabled point on the site with no accepted owner, by device, each opening its device page, until it is described ([device-onboarding.md](device-onboarding.md)).
- **Simple and detailed views.** A page that has both opens in Simple in Building and in Detailed in Engineering, so the Drivers pages open in Detailed (design lead, 2026-12-27). Each Drivers page has a simple view (cards, counts, the next action) and a detailed view (dense tables with chosen columns, filters, sort, CSV export and the full settings sheet; bulk edit by selection arrives at v0.7.1 with bulk edit, see "Phasing"). The choice is a personal display preference, kept per page kind. Both views read the same records and offer the same acts under the same rights; the detailed view adds no write that the simple one lacks. Each kind of write takes its own path: adding a network, editing driver, network, device and point settings and enabling points change site configuration (the `drivers` section of the site directory), so they are draft changes published through the change pipeline ([engineering-commissioning.md](engineering-commissioning.md), "Drafts by work package"); a point write goes through command authority; a device action goes through command authority under its own right, inside Toolbox write mode only where [remote-administration.md](remote-administration.md) lists it there. Time sync, reinitialize, communication control, acknowledging on the controller and a field schedule write need no Toolbox write mode (AIO-899).
- **Phasing.** At v0.5.1 Faults the networks come from the node file and Drivers shows them read-only, each with where it is set; scan, review and enable work there. At v0.7 Diagnose networks are added and edited on Drivers (AIO-311), and the toolbox's probes and Toolbox write mode open from the network and device pages. At v0.7.1 Commission the guided Add a device flow opens from Drivers (AIO-891), and bulk edit by selection on a Drivers table arrives with bulk edit by filter ("Where the engineering screens sit"): a selection is one more way to make the filter, and the change is written into a draft like any other bulk edit. Before that a selection serves only the network's review and enable step. The Modbus section arrives with its driver at v0.11.1 Energy, read only (owner, 2026-12-21); SNMP’s after it.

**Where the engineering screens sit** ([engineering-commissioning.md](engineering-commissioning.md), “Follow-up build issues”; milestones as Linear holds them). Model arrives at v0.5.1 with classification review by equipment and naming rules entered as checked text, gains the allow list editor, slot survey and level table confirmation at v0.6 (AIO-253), and template apply and bulk accept by template at v0.7.1 ([device-onboarding.md](device-onboarding.md)), with the site’s own types, declared tags and words for a class, and the text that asks for a missing class (AIO-1188; [site-model.md](site-model.md), “Site types”). The allow list editor gains the page that opens points to agents at v0.11, for Administrators ([command-authority.md](command-authority.md), “Points that agents keep off”). Drafts holds drafts, the publish plan and publish (v0.5.1), and bulk edit by filter with the CSV round trip (v0.7.1). Readiness holds the board and its worklist, including the coverage worklist, bulk binding and binding by hand (v0.7.1); point checkout on a phone opens from a Readiness row or the equipment page, with no page of its own. Sequences holds shadow, divergence and the promotion checklist (v0.10), then the sequence editor, where each program runs with its roll out, and the values sheet (v0.10.1, [engineering-workflows.md](engineering-workflows.md)); Tests holds the functional test screens (v0.10).

**The Security page** (owner decision of 2026-12-21; AIO-278, AIO-268). One read-only page answers what an IT or OT reviewer asks about the node, for anyone with Read audit:

- **Needs attention first.** Each posture row that is not as it should be, worst first, with why it matters and a link to the page that changes it. A row the node cannot read says “unknown” and counts as needing attention, never as fine.
- **The posture rows** of [node-lifecycle-security.md](node-lifecycle-security.md) and of the notes that add to them: listeners, certificates and crypto profile, where the data key is held, people without a second factor where their role needs one, outside-party access and when it ends, agents and their sponsors (marked when the sponsor is past the provider sign-in limit), updates, the last bundle and the last audit export; and, from the threat model, each named proxy and the interface it is on (F7), when the chain head last left the box (F10), whether the host firewall profile is on, an owner-held site with no owner administrator who can sign in with a password alone or one whose last grant is about to run out, accounts, identity providers and group rows an outside party made in the owner's name, security contacts an outside party set, and companies set before the site was owner-held, that nobody has confirmed, whether security notices reach anybody and, on an owner-held site, anybody of the owner's side ([notifications-escalation.md](notifications-escalation.md), “Security notices”), and whether the site has declared its remote address ranges or said it has no VPN onto the management network ([remote-administration.md](remote-administration.md)). The posture register holds the full list; a note that adds a row adds it there.
- **The network exposure statement**: what the node listens on and what it reaches out to, as `kelva exposure` prints it, with a printable copy.
- **No act of its own.** Ending access is done on People and roles or Sessions and access windows, which each row links to, so no act has two homes. A person without the right for the linked page sees the row without the link.

**Which page a person lands on.** Three rules, in order, each skipped when its page has not arrived or the person may not use it:

1. The person's own landing choice, a personal preference (AIO-557): any page they may still use. Choosing a page chooses its mode.
2. The role's own first pages, in the order below.
3. The first page of the mode they are in: Now in Building; Open work in Engineering, or Drivers until Open work arrives; then the first page in the table's order that they may use.

The first rule decides where a person opens the workspace after signing in. Moving to the other mode with nothing open starts at the second, for that mode's pages. The role's first pages are for a person whose only role, beside Viewer, is the one named; anybody with more roles skips the second rule and, with no choice of their own, signs in to Now.

| Role | First pages, in order |
| --- | --- |
| Operator, Viewer | Now |
| Technician | My visit while it lists a job or something they hold (from v0.9 Notify), then Now |
| Owner | Site summary, then Now |
| Engineer | Open work, then Drivers |
| Analyst | Cases, then Now |
| Security administrator | Security, then Sessions and access windows (from v0.8.1 until Security arrives at v0.11.2), then Now |
| Auditor | Audit, then Now |
| Administrator | Now |

A facility manager has no role of that name: they hold the role that fits their work and choose Site summary as their landing page. An Analyst works on fault cases or on energy. From v0.11.1 the form that gives the role asks which, and for energy it sets the person's own landing choice to Energy, where they have not made one. The choice is the person's to change. It is a preference and not part of the grant, so it is not in the `access` section and decides no right. The table is a design lead call (2026-12-21; by mode, 2026-12-27).

**Energy as a landing page** (owner decision of 2026-12-21, AIO-342). From v0.11.1 Energy, a person who works on energy opens Kelva on Energy. It adds no landing rule: it is the person’s own landing choice, set by the form as said above for an Analyst. The form asks the same for a role the site defines that holds Energy work. A choice the person may no longer read falls to the next rule. The pages are in [metering-energy-emissions.md](metering-energy-emissions.md), “The energy pages”.

### Addresses

Every page has a URL built from the stable id: `/e/eq_…` for equipment, `/s/sp_…` for a space, `/p/pt_…` for a point, `/cases/…`, `/alarms/…`, `/occupants/oq_…` for a request and `/occupants/cc_…` for a comfort call. A name in a URL is accepted and redirected to the id, never stored. Links in email, webhooks and reports use these addresses, except in a report’s HTML file, which holds no link, so a link from an alarm email opens the right page on any screen.

A few addresses name a view, not a record: `/class/<class>` for an equipment summary, with the place as a parameter; `/attention/shelved`, `/attention/suppressed` and `/attention/out-of-service`; `/visit` and `/unsent`. The class there is a name from the vocabulary, not an id of this site. A name the site's vocabulary does not hold gets a page that says so, never an empty table.

### Search

One search box finds any place, equipment, point, schedule, case or report by name, display path, id or class label (“AHU-3”, “supply air temp”, “pt\_01J…”, “VAV”). Results are grouped by kind and ordered by place nearest to the current one. Typing the filter language from AIO-9 (the Haystack filter plus a class test) runs it as a query and lists matching points or equipment; this is the data specialist’s door and the same filter every API caller uses. Search runs on the node against the published model revision, so every client gets the same answer.

### Live data and the “not live” rule

A page opens one event stream for the ids it shows and follows it. Long lists render only the rows on screen and subscribe only to those, which keeps a large site under the stream’s per-stream cap (a guess of 2,000 points in AIO-18).

A value is shown as live only while the stream is confirmed. If two heartbeats are missed (the stream sends one every 15 seconds), the page shows a red “not live since 09:42” band, greys every value and shows its age, and stops colouring anything by value. On reconnect it resumes from its sequence number and the band clears. This is the workspace’s one safety rule for reading: a stale screen that looks live is a hazard.

The same care holds for what the node does not do yet. Pages, reads and sheets gather sections from services that arrive in later releases. A section or count whose service this node does not run says “not available on this node yet”, never “none” and never 0, in the read operation as well as on the page.

## Pages generated from the model, and floor plans

Every page is built from the published site model revision, never drawn. A page template is chosen by class and fills itself from accepted facts: the equipment’s class, its points’ roles, what feeds it and what it serves. Two sites with the same equipment look the same, which is the operator’s pain the personas note names (“graphics that differ per site”).

### Page kinds

| Page | Built from | Sections |
| --- | --- | --- |
| Site and building | Site and building rows | Attention counts, open overrides, equipment by kind with a status dot each, the floors, node and network health |
| Floor or space | Space rows, equipment located there, points about the space | The space’s own values (temperature, setpoint, occupancy, CO2 where present), the equipment serving it, the floor plan where one exists; from v0.5.2 its comfort calls, with “log a call”; from v0.16 its requests, with “ask for somebody” ([occupant-services.md](occupant-services.md)) |
| Equipment summary (AIO-938) | An equipment class within a place, and its template’s key roles | One row per unit of the class: each key value with its unit, quality and age, who is in control, and open alarm and case counts. The unit’s name is a pinned first column; at most 12 value columns. “Sorting a table of live values” below says how it sorts. Opens from “equipment by kind”, at `/class/<class>` with the place as a parameter |
| System | Equipment groups (loops, systems) and the feeds relation | Members in flow order, one summary value each, served equipment rolled up (for example 42 VAV boxes: 3 in alarm, 5 overridden, 2 not live) |
| Equipment | Equipment class, point meanings, feeds, deployments, schedule resolution | Header with state; for a unit that has parts to draw, the generated picture with live values on each part at the top and the list of every part and point under it, and points, trend, timeline, attention and changes, each in the view that “Where each part of a unit's page is” names (owner decisions of 2026-12-20 and 2026-12-27, AIO-242; how the picture is drawn, in 3D or flat: [equipment-views.md](equipment-views.md)); for any other unit, and until the parts exist, key values grouped by role; a 24 hour trend of the key values; attention and open cases; overrides on its points; the schedule that governs it; what runs on it (sequences and fault rules, with mode and evidence level); fed by and feeds; its documents by kind, with the nameplate photo first (v0.8.1, [file-store.md](file-store.md)); recent changes from the journal; from v0.10.1 a “How it is meant to run” view, for every class (AIO-941) |
| Point | Point row and meaning, binding, device object | The point display at full size, the “why” panel open by default, trend, alarm rules, history status, source device and object, and the override action where the person may write |

**Sorting a table of live values** (AIO-938). The node sorts, not the page: one read operation takes the place, the class, the sort column and direction, and returns pages of 100 rows from one snapshot. A value that is stale, bad, never read or missing sorts last in either direction, with its reason in the cell. The rows on screen then follow the stream, and only those, but the order stays as it was read: a row that jumps while a person reaches for it is a wrong click. The head says “sorted at 09:42” and offers to sort again. Export takes every row the person may read, not only the page, up to 5,000 rows (a guess); above that it is refused with the count, and a smaller place narrows it.

### Templates by class

An equipment template is a list of sections, each naming point roles in display order. Air handler, for example: supply air (temperature, setpoint, static pressure, fan command, status, speed), return and mixed air, outside air and economiser, heating and cooling coils, filters. The first release ships templates for the fifteen equipment kinds the library’s point dictionaries cover (air handlers, rooftop units, VAV and fan-powered boxes, fan coils, energy recovery units, heat pumps, chilled and hot water systems, cooling towers, heat exchangers, pumps, drives, zones and the system level), plus a generic template that groups by Brick point class. The section each role goes in is Kelva’s own data, keyed by Brick class; presentation is not the library’s business, so nothing is asked of it.

Two rules keep templates honest. A point that matches no section is listed under “Other points”, never hidden. A point whose meaning is only proposed, not accepted, shows with a “not confirmed” mark, because automation does not use it either (AIO-9).

**How it is meant to run** (AIO-941, v0.10.1; first planned for v0.10). A read-only view of the equipment page in both modes, for every class, with or without a picture. It says in plain words what should happen on the unit: each deployed sequence with its description, mode and evidence level, the schedule that governs it, and its as-commissioned values beside the present ones, differences first. The as-commissioned baseline is the site revision an owner accepts at handover ([engineering-commissioning.md](engineering-commissioning.md), “Acceptance”; AIO-261, v0.12), so before a handover every such value reads “not recorded”, never as if it matched. A value always shows its date and source. Text an agent wrote is shown as intended operation only after a person accepted it, with that person’s name. Settled on 2026-12-22 (design lead): a site program’s description is its own written sequence, and a library program’s is the one the library ships, read-only ([engineering-workflows.md](engineering-workflows.md), “The written sequence”); with neither, the view says “no written sequence”. Nothing stands in for the baseline before the handover. A unit value still shows its own source and date and whether it is confirmed or assumed.

Templates are code and data shipped with the node release, versioned with it. From v0.10 a site may copy a page template and change its sections, their order and its air path, and assign it to a class, a site type or one unit, the most exact winning (AIO-297); until then a site that needs a different layout uses a saved trend view. Where a class has a natural flow, its template also holds an air path (outside air, mixing, filter, coils, fan, supply), and the page leads with a picture of the parts the unit really has, in that order, each with its live value ([equipment-views.md](equipment-views.md)). It is generated from the site model and point roles, not drawn by a person, and the first release has it for air handlers and terminal units only.

### Floor plans

A floor plan is an uploaded image of one floor or space with markers placed on it.

- **Image.** PNG, JPEG or WebP, at most 8 MB and 8,000 pixels a side (about 7,000 by 7,000 for a picture with transparency, which takes more memory), checked by the node on upload and kept in its file store, as every image is ([file-store.md](file-store.md)). SVG is refused in the first release because it can carry script; a person exports the drawing to PNG. From a PDF, a person chooses a page and the workspace makes the picture, in a browser that can keep the PDF apart (next section).
- **Markers.** Each marker is a point or a space, at a position stored as fractions of the image’s width and height, with an optional short label. A space marker shows that space’s representative value, usually its temperature.
- **Colour by value.** A marker is coloured against a band: the space’s setpoint plus or minus its deadband where both exist, otherwise the point’s display range. The value is always printed in the marker as well, so colour is never the only signal. A marker whose value is not ok, or a page that is not live, is grey and hatched with its age.
- **Editing.** Placing markers is a presentation edit: live, journaled, with the Edit floor plans right, and saved as a numbered revision with author and time (owner question 2). Floor plans and their markers are part of the configuration export and the backup bundle (AIO-17).
- **Later.** Shaded zone regions, layers and symbols come with the drawn editor after the first release.

#### A page of a PDF as the picture (AIO-1066, v0.8.1)

Building drawings arrive as PDF sets, so the upload also takes a PDF. The person sees its pages, chooses one, crops and turns it, checks the preview, and the workspace uploads a PNG as if they had picked that. The node gets the picture through the ordinary image upload and never the PDF. The picture is a proposal like any other: nothing is read out of the drawing.

A PDF is hostile input, and a parser of hostile input must not run in the page that holds the person's session. It runs in a **sealed frame**:

- **One document of its own.** The node serves one static page for the frame, with the reader inside it. The iframe has `sandbox="allow-scripts"` and nothing else, and the page's own policy says the same, so it is sealed even when somebody opens its address directly. It has an origin of its own that matches nothing: no session cookie, no storage, no way into the workspace page. The frame is never visible, so code in it cannot draw a false control.
- **Its policy.** `sandbox allow-scripts; default-src 'none'; script-src '<hash of its one script>'; worker-src blob:; connect-src 'none'; form-action 'none'; base-uri 'none'; frame-ancestors 'self'`. It is a response header, because `sandbox` and `frame-ancestors` count for nothing in a `meta` element. The script stands inside the document because a separate file would arrive at the node as a cross-site request, which the door refuses. The build writes the script's hash beside the page, and the node puts it in the header from there. A test on the release binary holds that the two match.
- **The workspace page's policy names `frame-src 'self'`** and is otherwise unchanged. This is a wall of its own: the frame's policy does not stop the frame from changing its own address, and this directive stops it from reaching another host. A test holds it.
- **The PDF is opened and drawn in a worker** inside the frame. Hostile code in a PDF lands in that worker, which has no document, no address to change and no peer connection. The frame's own script does five things: start the worker, hand it its channel, check the worker's answers, stop the worker, and hold its thread for the check below. It never holds the PDF.

**Only where the browser keeps the frame apart** (owner, 2026-12-22). A hostile or very large PDF can use up the memory of the process that opens it. Where that is also the workspace's process, the page ends with it, stop switches included, until the person reloads. So Kelva opens no PDF there and asks for a picture instead. The page finds out by how the browser behaves, never by its name, because a browser can change this in any version:

1. For every new frame, before it gets a byte of the PDF, the page asks the frame's script to hold its thread for 150 ms. Meanwhile the page watches a timer of its own that ticks every few milliseconds. The script holds its thread in a loop on the monotonic clock, never with a timer: a frame that only waited would pass everywhere, and the page could not see the difference.
2. The answer counts between 140 ms and 1 second after the question, by the page's clock. The page kept ticking, with no pause of 75 ms or more: the frame runs on a thread of its own, and this frame gets the PDF. The page stood still: the frame shares its thread, and with it its process.
3. An answer that comes too early, too late or not at all does not pass, nor does a pause for another reason, such as a busy page or one in the background. The page tries up to five times. One pass is enough. More tries are safe, because every real hold stops the page where the thread is shared. After the fifth it removes the frame and opens no PDF.

Where the page stood still for the whole hold each time, the person reads: "This browser can't open a PDF safely here. Export the sheet as a picture, or open Kelva in another browser." Otherwise: "Kelva could not check whether this browser opens a PDF safely. Try again, or export the sheet as a picture."

The check shows a thread of its own, from which a process of its own follows only in the way browsers are built today. AIO-1066 therefore also ends the frame's process by force in each browser that passes, and looks whether the page goes on. A browser that passes the check and loses the page is a defect to bring back to this note.

**One frame for one PDF, with a gate.** Each PDF gets a new frame, and there is never more than one.

- The page takes "ready" only when `event.source` is its own frame's window. The origin reads "null" for every sealed frame and proves nothing.
- It then sends the frame two channels. The first goes to the worker and carries only the fonts, the maps and the PDF; the page closes its end as soon as they are sent. The second stays with the frame's script, which is the gate. The page's questions and the worker's answers pass through it. It lets one answer through for each question, after it has checked the number, the kind and the size. At the first wrong one it stops the worker, says so and closes. A large wrong answer then fills the frame's process, never the page's. The page checks every answer again.
- The page closes the second channel at an answer nobody asked for, a wrong number or a wrong shape, and at a cancel, a time-out or a new PDF. Nothing can arrive after that.
- Three answers exist: a page count, an `ImageBitmap` and an error code. A page count is a whole number from 1 up, and only the first 500 are offered. A bitmap has the size that was asked for; any other is closed undrawn. A wrong count or a wrong size reads "damaged file". The page words every message itself and never shows text from the PDF or the reader.
- The fonts and character maps go over the first channel all at once, before the PDF. The page never fetches anything the worker names, since that would be a request with the person's session.

**From pixels to the picture.** The chosen page is drawn once, whole, at the largest size inside the limits. The page puts the bitmap on a canvas of its own, and the frame is gone before that page is shown. The person crops and turns that picture, and the workspace makes the PNG from it, so a crop gets no finer than the whole sheet. Choosing another page starts again with a new frame. The page then decodes the PNG it made and shows that, so the person checks the bytes that are sent. This matters where a browser changes what a page reads from its canvas, as some do against tracking. Hostile code could still hand over a different drawing. Only a person who compares the preview with the sheet sees that.

**The page keeps the clock, and ends the reader.** It closes its channels, asks the frame to stop its worker, waits at most 1 second and removes the frame either way. The same happens when the dialog closes, the person leaves the page or signs out, or picks another PDF. From then on nothing can arrive. That the worker stops computing is up to the browser. If the frame did not answer, the page opens no other PDF until it is reloaded, and says so. After a reload the PDF is not opened again by itself.

| Limit | Value | What the person reads |
| --- | --- | --- |
| Size of the PDF | 50 MB, as for a document | The file is too large. Export the one sheet, or upload a picture |
| Pages offered | The first 500 | The set has more pages. Split it, or export the one sheet |
| Page previews | 240 pixels on the longer side, one at a time as they scroll into view, 20 seconds each. One that runs out of time ends the PDF | The page took too long. Export the one sheet as a picture |
| The drawn page | 8,000 pixels a side and 50 million pixels in all, before the crop. A PNG from a canvas carries transparency, so more than that is over the node's limit of 200 MB for a decoded picture | The size it was made at |
| The PNG | 8 MB, after the crop. Above it, the picture shrinks by a fifth at a time. It never shrinks below 2,000 pixels on the longer side, and a crop that is already smaller is not shrunk | The size it was made at; if it is still over 8 MB then, "Too detailed. Crop it, or export the sheet" |
| Time to start the frame | 10 seconds | The PDF reader did not start. Upload a picture |
| Time to open | 20 seconds | The file took too long to open. Export the one sheet as a picture |
| Time to draw | 20 seconds | The page took too long. Export the one sheet as a picture |
| A PDF that needs a password to open, a damaged file, no such page | Refused | Which of the three it is, and that a picture works |

50 MB, 500 pages, 20 seconds, 150 ms and the shrinking steps are guesses to confirm in AIO-1066, as is the largest canvas of each browser that passes the check. A PDF whose only password is the owner's opens, as in any reader. Links, forms, attachments and scripts in a PDF are not drawn and not run. The picture upload always stays.

**The reader** is pdf.js (`pdfjs-dist`, Apache-2.0, 6.5.438 in the trial), about 2.1 MB, loaded only when a person picks a PDF. WebAssembly is off (`useWasm: false`), and the policy refuses the evaluation of code. The JavaScript decoders for JPEG 2000 and JBIG2 load through `import()`, which the policy refuses too, so the build puts them into the script. `maxImageSize` and `canvasMaxAreaInBytes` are set, which bounds a part of the memory. The build pins the version like any package, and a new one runs the hostile files again.

**Its package holds files under other licences:** the character maps and the Foxit fonts (BSD), the decoders (BSD and Apache-2.0), and four Liberation Sans fonts under the GPL version 2 with exceptions. **Those four are not shipped,** and the gate would not notice them, because it reads only the licence that a package declares. They stand in for Helvetica and Arial where a PDF names one of these and does not carry it. Without them the reader takes a font of the person's computer, so the same PDF can look a little different on another computer. The trial's six sheets carry their fonts and came out the same without the four.

**What the trial showed** (2026-12-22, a throwaway page and server, not Kelva's code; Chromium 159 and Firefox 162 on Linux, and by the reviewer in Chromium 160 and Firefox 162 on a Mac):

- **The check tells the browsers apart.** With the frame's thread held for 150 ms, the longest pause in the page was 4 to 10 ms in Chromium and 148 to 161 ms in Firefox, over 35 tries each, 30 of them with three busy programs for each processor core. Chromium told to keep every frame in one process gave 150 ms as well. The reviewer found no setting of Chromium that passed with a shared process. So today Chromium on a computer opens a PDF, and Firefox asks for a picture.
- **Drawing.** Six sheets from six real drawing sets came out right at 6,000 pixels, five in under 2 seconds and one, full of JPEG 2000 images, in 5. Four matched pdf.js in an ordinary page to within one pixel. One differed in 196 scattered pixels, and one mostly by a vertical line one pixel wide. One PNG came to 8.2 MB, so the picture does have to shrink.
- **Hostile code** in place of the worker, and then of the frame's script, could not read the cookie, storage or the workspace page, and nothing it sent reached the node with a session. The worker reached nothing at all. The frame's script could send one request without a session by changing its own address, which the door refuses as cross-site. It could also make the browser send STUN packets and open a connection to another host through a link hint. Without `frame-src` in the page's policy it reached another host by changing its address.
- **The channel.** A worker that answers without end got 1 message to the page in Chromium and 9 in Firefox before the channel closed, and none after. An answer that came after a cancel never arrived. The trial had one channel and no gate, and there the reviewer found the reason for the gate: the page has to take a message in before it can check it, and one wrong answer of 1,000 MB took its process to 2,140 MB. With the gate it stayed at 87 MB in Chromium 160, and right answers came through.
- **Broken files.** Encrypted, truncated and mislabelled files, a page of 9,000,000,000 points, an image claiming 60,000 by 60,000 pixels and a false page count were refused or drawn within the limits. Two files that never finish were stopped by the clock, and their worker's computing ended within a second of the frame's removal in both browsers. An earlier version of the trial left a worker running after the frame was removed, and the reviewer measured about 2 seconds in Chromium 160, so AIO-1066 measures it again. The longest pause in the page was under 0.05 seconds while the frame worked, and under 0.25 seconds while the page made the PNG.
- **Memory is not bounded, the limits above notwithstanding.** A 2 MB file that unpacks to 2 GB took 4.2 GB for some 14 seconds. In Chromium that was the frame's own process: the page went on, also when that process was killed, and the next PDF opened (in the trial's page, which did not have the rule about a reload). On a computer with little memory such a file can slow everything until the clock ends it. The system may also end a program to free memory, and that can be the browser. A process of its own does not protect against that.
- Not tried: Safari, phones and tablets, Windows, a real scan, Kelva's own server and policy.

**Set aside.** Opening the PDF in the workspace page itself, or in a plain worker of the node's origin: the policy would then be the only wall. Opening it in every browser with a warning first: the owner chose the picture instead. A list of browsers that may open one: a list does not notice when a browser changes. Sending the PDF to the node: it parses none ([file-store.md](file-store.md)). A command in `kelva-cli` that makes the picture stays the fallback for a site whose browsers do not pass the check: the `hayro` crate (MIT or Apache-2.0) drew the same six sheets, five in under a second and the JPEG 2000 one in 33. The person would need the command line tool for it, so it is not the first choice.

## The point display and “why is this value”

### One point display

Every value on every page, the floor plan included, is drawn by one component in three sizes: a cell in a list, a tile on a page, and the full display on a point page. Each size shows the same five facts, in the same order and with the same symbols.

| Fact | Shown as | Rule |
| --- | --- | --- |
| Value | The number or state, formatted with the point’s precision; states use the point’s state text | Device-supplied state text is plain text, capped in length |
| Unit | The display unit after conversion; the point’s own unit on hover | A temperature difference converts as a difference, never as an absolute temperature |
| Quality | Nothing when ok; otherwise an icon and a word: stale, bad, down, disabled or never read. The device’s own flags are separate words beside it: fault, overridden at device, out of service | Quality is never shown by colour alone |
| Age | Hidden while fresh and ok; shown as “4 min” when stale, not ok, or when the page is not live | Age comes from the node’s monotonic clock, never from the device’s time (AIO-8) |
| Who is in control | A badge for commandable points, naming what is in control of the point’s priority array: Emergency, Operator, Demand, Agent, Request, Sequence or Schedule; a field schedule, observed or managed; “Outside at 8” for another writer’s slot on a device array, or “Outside” with no number over a virtual array; “Default” for the relinquish default, marked “following” on a shared point; or “Left at” a value when the array is empty and the point has no relinquish default | A shadowed claim adds a small mark; an override shows its end time |

The badge’s level names are the node’s level names, not BACnet numbers; the slot number appears only for another writer’s slot on a device array and in the “why” panel. Request (slot 13) reads “Request” and names the tenant app, or the number of requests when several after-hours requests stand behind one claim; the panel lists each with its app and its end. The occupant reference the app passed is shown only in the panel and in a request's detail on the Occupants page, as untrusted text, and only to a person who may end requests ([after-hours-requests.md](after-hours-requests.md)).

A value the node has never confirmed is never drawn as if it were live. A point that was never read shows “never read”, not 0.

Other notes may add marks to the display through one slot after the badge, each a word with an icon and never a colour alone. The engineering note (AIO-176) adds two: “checked out” with its date, and “in commissioning” for equipment under commissioning.

### The “why is this value” panel

Any point display opens the panel (click, tap, or the keyboard). It answers story S13 in three tabs, each from one existing node query, and joins nothing the node has not already recorded. A fourth tab, Lineage, arrives at v0.8.1: who reads and who writes the point, from records the node already keeps ([graph-views.md](graph-views.md), AIO-880).

| Tab | Answers | From |
| --- | --- | --- |
| Control | Which claim is in control: level, writer, value, reason, since and until, and the audit record that placed it. Every weaker claim it shadows, in order. Outside values, each with its slot on a device array and the time first seen. For an agent claim: the agent, its sponsor, its lease and the proposal it came from | The “why does this output have its present value” query (AIO-15) and the last priority array read |
| Logic | From v0.7 Diagnose, for each fault rule that reads the point: the rule, its last answer and a link to its live logic view (AIO-878). From v0.10, for a sequence claim: the deployment, its revision and evidence level; the last frame’s inputs with their qualification verdicts, and its outputs; a link to the live logic view of the graph with current values | The frame receipt and the inspection calls (AIO-31); the shared graph canvas ([graph-views.md](graph-views.md)) |
| Timeline | The equipment’s schedule, overrides, demand events and sequence activity for today and tomorrow, with “now” marked | The equipment timeline (AIO-56) |

For a point nobody commands, such as a sensor, a Source tab takes the Control tab's place: the device and object it is read from, how often, the last sample’s time and quality, any binding or derivation it feeds, and its alarm rules. The Logic tab (the fault rules that read it, from v0.7 Diagnose) and the Lineage tab (v0.8.1) stay, since most fault rule inputs are sensors.

The panel lists facts and links; it does not explain in prose. With AI on, the assistant may add a labelled explanation in its own panel, citing these same records (see the AI section).

## The attention list, cases and overrides

### The attention list (the alarm list design AIO-95 asked for)

The attention list is the operator’s working list. At v0.5 it holds alarms; from v0.5.2 open fault cases join it as a second kind of row (AIO-100, AIO-959), with the boundary the alarm and fault notes agreed. It is one read operation on the node, so the workspace, the phone and an agent see the same list in the same order.

**Order.** Active and unacknowledged, then active and acknowledged, then cleared but unacknowledged where the class requires it. Within each group, by priority (Critical, High, Medium, Low), then oldest first. A fault case sorts by its severity mapped to the same four priorities.

**Case rows** (v0.5.2). A case that holds a posted alarm is one row, the case, and sits where that alarm’s state puts it. A case with no posted alarm sits by its own state: New with the unacknowledged, Acknowledged to Fix claimed with the acknowledged, Re-test in the last group. Such a row has nothing to acknowledge, so it offers the case’s own moves instead and cannot be selected for a bulk acknowledgement; the selection says how many rows it left out and why. A bulk acknowledgement on rows that hold a posted alarm acknowledges the alarms only. The header’s attention counter counts alarms, a posted one once, because an alarm is what somebody must act on within a day. A site can turn posting off, even for severity 1, so the counter shows beside the alarms, whenever it is not 0, how many severity 1 and 2 cases in the list hold no posted alarm, as “2 cases”. That part never folds either. The list’s own head counts alarms and cases apart, at every severity.

**Always-visible counts.** Shelved, suppressed and out of service alarms live in their own views. Their counts sit in a strip above the list on every screen size, which stays in place when the list scrolls and cannot be filtered to zero silently. A filter that hides rows says how many it hides. The strip is there from v0.5, but the node counts these states only from v0.7.1 (AIO-97), so until then each count reads “not available”: an enable condition can already quiet an alarm at v0.5, and “Suppressed 0” would say otherwise.

**The three views** (AIO-939, v0.7.1). Each count opens its view, a part of Attention at `/attention/shelved`, `/attention/suppressed` and `/attention/out-of-service`: what is quiet, why, by whom, and until when. A shelf shows its end time and an out of service mark its review date. A suppression with no end time says what ends it, such as “until the supply fan runs” or “until the device answers”, never a blank. Critical rows come first in each view and are marked.

**A row.** Priority, as a word and a shape (not colour alone); the subject as equipment and point with its place; the condition (high, low, state, command failure, no data, device offline, or the case’s rule name); value against limit, with the point display; since when; acknowledgement state; class. A device offline row shows how many point alarms it rolls up and expands to list them.

**Detail, in the side panel.** Value and limit with a small trend around the onset; occurrences; notes, newest first; the response steps from the rule or its class; the rule and its change history; for a mirrored alarm, the device’s own event text as untrusted plain text.

**Actions, by right.** Acknowledge with an optional note, or a required one where the class says so. Add a note. Shelve with a reason and an end time (default 8 hours, at most 7 days). Take out of service, with its own right and a review date. Both have dialogs from v0.7.1 (AIO-939). For a Critical alarm the shelve dialog says that Shelve Critical is needed; a person without it sees that reason in place of the button, and the node refuses the act whatever the page shows. Several rows can be acknowledged together, never a Critical one and at most 50, each journaled as its own act. Edit the rule with a required reason, under the operator or engineering alarm right (AIO-10), from v0.9, when the rule editor arrives (AIO-488) with the test of a rule beside it (AIO-441); from v0.5 until then rules are written and edited through the API (AIO-656), and the list offers no Edit.

**New Critical alarms.** A new Critical row is announced to screen readers through a polite live region and flashes the attention counter once. An audible cue is off by default and can be switched on per workstation, never per site, so a phone in a pocket stays quiet.

**An office alarm screen, still to be designed** (AIO-940, v0.9). The owner agreed on 2026-12-21 that a workstation in the plant office should show the attention list all day with nobody signed in. Its session, its limits, its setting and its threat-model row are designed on the issue before anything is built. Until then every session belongs to a person who signed in, and none is exempt from the session limits.

### Fault cases

Cases have the two orders the fault note set: the operator’s by severity and age, the engineer’s by impact and recurrence. A case page shows the card’s description and ranked diagnoses, the frozen evidence with a trend of the evidence span, the playbook steps mapped to the case states, the work item, every case event with name, time and note, and the re-test receipt. Each figure of impact carries its basis in words. From a case, the equipment, the evidence trend, the playbook and the work item are one step each. From v0.7 Diagnose a “Why” tab draws the fault rule from the values recorded on the frame that opened the case, with the path that made it true marked ([graph-views.md](graph-views.md), AIO-879). The coverage report and the trial reports sit beside the case lists and use the report view. From v0.8.1 a person with Case triage selects cases in a list, or takes the list’s filter, and opens “Findings report”: the preview in the report view, with a field for the summary and one per case, and Issue.

### Overrides and the register

The override action lives on the point display wherever the person may write. The dialog asks for the value in display units, a reason from the short list (testing, comfort complaint, maintenance, equipment fault, other) plus free text, and an end time defaulting to 4 hours. “Until released” appears only for a person holding that right and then asks for a review date. Before the person confirms, the dialog shows the node’s plan: the outcome it expects (applied, or shadowed by a named level, or refused with the rule and the allowed range), the limits that applied, and the value the point will then have. The button commits that plan.

After commit the display shows “pending” until the node reports one of its four outcomes: applied, shadowed, refused or failed. The workspace never shows the new value before the device has read it back.

The register page is the list AIO-15 defines: every claim above the Sequence level plus outside overrides, with release, extend and take over as the viewer’s rights allow. A slot a field schedule holds is listed as that schedule and offers no takeover. Overrides past their review date, and those expiring within 8 hours, are flagged at the top.

## Trends and the one report view

### Trend views

A trend view is a set of series, a time range and a layout. It opens from any page (the equipment’s key values, a point, a case’s evidence) or empty from the Trends section.

- **Honest drawing.** Gaps and status marks are drawn as breaks labelled with their reason, never bridged. Long ranges draw each bucket’s minimum and maximum so short spikes stay visible (AIO-55). Interpolation is off by default and labelled when on.
- **Context on the chart.** Overrides as shaded bands, alarm occurrences and case onsets as markers, schedule occupied periods as a strip, each switchable.
- **Layouts.** Stacked panes sharing a time axis, up to four; two periods overlaid (this week against last week); one series per unit on its own axis, never two units on one axis.
- **Live.** A view whose range ends at now loads history once, then follows the stream, and obeys the “not live” rule.
- **Saved views.** Personal by default. A person with Share a view may share one with the site, where it appears in Trends and on the pages of the equipment it covers. A saved view stores ids, never names, so a rename changes nothing (owner question 2 covers shared views with floor plans). Saved trend views arrive at v0.8.1 (AIO-484).
- **Export.** The view’s data as CSV or JSON through the history read the view used, with units in the column headers and the time zone stated.

### One report view

A report is a document the node builds, never a page the browser assembles. The node returns it through one catalog operation per report kind, so the workspace, a script and an agent get the same figures. The workspace has one component that shows any report.

| Part of a report | Content |
| --- | --- |
| Header | Title, kind, generated at (site time and UTC), node version, site model revision, the parameters it was run with, and its basis in words (“episodes per unit per month over labelled episodes only”) |
| Tables | One or more tables with typed columns: each column has a name, a type, a unit and a basis, which says where its values come from: worked out by the node, recorded by a person, or taken from the library. A cell may state a basis of its own. A cell with no value is null with a reason from a closed list, such as “not known” or “no estimate”: never 0, and never an empty cell with nothing said. Rows may link to an id, which the viewer turns into a link |
| Statement | Optional. Words a named person wrote, labelled as theirs and kept apart from the node’s figures |
| Notes | What the report does not claim, in words. A figure with no basis is left out, not shown as 0 |

A table may ask to be drawn as blocks, one row under the other with each column as a labelled line, for rows that hold sentences. That is a property of the table, so the view needs no code for a kind.

The viewer sorts and filters tables, totals numeric columns where the report says a total is meaningful, and exports. JSON exports the whole document as the node returned it. CSV exports one table at a time, with units in the header row and the file name carrying the report kind and time; the header part stays in the JSON. A null cell is written as its reason in words, so a spreadsheet’s total leaves it out and a reader sees why. A text cell that a spreadsheet would read as a formula is prefixed, and a numeric cell never is ([units-locale-time.md](units-locale-time.md), “Exports”). A print style sheet lets the browser print or save as PDF; this is not the PDF reporting of FS-16, which stays in Next.

**One HTML file.** A report that leaves the node for someone who never signs in is also offered as one self-contained HTML file: the findings report from v0.8.1 and the handover report from v0.12. The node makes it from the same document with one renderer that knows the shape and no kind. It holds no script, no link and nothing it would load; every text in it is escaped; and it goes out as a download. Its own content policy allows nothing but its style block, by hash, and images written into the file as `data:`. The renderer writes at most one, a firm’s logo in PNG, JPEG or WebP whose digest the document names. It prints the document’s digest.

The first release has these reports, all on this one view: the monthly alarm report (AIO-923), the fault coverage report and the trial report (AIO-16), the divergence report of a shadow deployment (AIO-31), the handover report (AIO-17, AIO-176), the findings report (AIO-924), the override register export, and the site summary below.

## The Now page, the site summary and the audit reader

### Now: the home page

The Now page answers “what needs me” for the place selected, the whole site by default. Top to bottom: the stop switch state, any checkout run the person is in, one “needs you” list, then “since you were last here”. It is the same page on a phone, stacked.

**One list, ordered by urgency** (owner decision 2026-12-20, AIO-231). The “needs you” list merges the attention list (alarms and fault cases, in its own order) with every other item that asks a person to act by a time: overrides ending soon or past review, maintenance and out-of-use marks ending, comfort call follow-ups due, occupant requests that need a person ([occupant-services.md](occupant-services.md), “On Now”), one-off schedule changes today, rounds overdue, node conditions (an update waiting, a failed backup, disk), and three rows from [alarm-handling.md](alarm-handling.md): “Critical alarm not watching” each day for a point taken out of use under a Critical rule, an occurrence acknowledged more than 12 hours ago and still active with its owner, and a handover sheet nobody has taken over, which sits at the top. Rows are grouped by urgency: alarms by priority first, then items due within the hour, then items due today. Each row says what it is, where, and when it is due, and carries its one action (acknowledge, extend, release, log the follow-up). Filter chips narrow it by kind and priority; the place comes from the rail, as on every list of Building. The attention list keeps its own page under Attention; the Now list only reads the same records, so nothing is acknowledged or changed twice. The rail and the line with the path and the views stay as “The shell” defines them; an activity-first shell without the rail and a picture-first home were drawn and set aside.

The list arrives at v0.5 with alarms and open overrides, read only. Fault cases join at v0.5.2 with the attention list (AIO-959), and comfort call follow-ups with them (AIO-1252). Overrides gain their acts at v0.6, and every other kind joins with the feature it comes from.

**What the assistant found** (owner, 2026-12-24, AIO-1253; from v0.11). Proposals, with AI on or off, and on a site with AI on the assistant’s remarks are rows of the same list, in the node’s order and never above an alarm: by their time where they have one, otherwise in a last group, “When you have time”. A remark about an open alarm, case, call or proposal is one labelled line inside that row and changes nothing else in it. The header counters do not count them. Under the list the node says in one line how much the assistant looked at, when it last looked, what it will look at again and what waited. While somebody works in the list, a new assistant row waits behind a line. With AI off only the proposals show. [assistant-and-operator.md](assistant-and-operator.md) has the rules, with those for interrupting a person.

**A checkout run you are in** (design lead, 2026-12-22, AIO-254; from v0.7.1). A technician who locks the phone, takes a call or signs in again in the middle of a checkout lands on Now, or an engineer on Open work, and must find the run again in one tap. So while a person is in a run that is not sealed, as the one making the test writes or as the witness, both pages show one line for it above their lists: the equipment, the run's state (under way, paused or finishing, as [engineering-commissioning.md](engineering-commissioning.md), “The states of a run”, defines them), who else is in it, and a link to its page. It shows whatever place is selected. It is a link and nothing more: the run is not an item of the list, and it is not ended, paused or released from here. From v0.9 My visit shows the same line at its top. The line goes when the run is sealed or the person leaves it, and it follows the “not live” rule like everything else on the page. Nobody sees a line for a run they are not in.

### “Since you were last here”, the AI-off twin of the morning brief

Story S14 asks for a morning brief. Its manual path is a factual summary from the journal, built by the node, with no model involved. With AI on, the assistant may write a short labelled paragraph above it that cites its rows; the summary is always there underneath, complete on its own.

**Since when.** Each person has a bookmark: the journal sequence number up to which they marked the summary seen. A first visit uses the last 24 hours. The person can also pick “last 8 hours”, “since yesterday 17:00” or a time, which is how a shift handover reads the previous shift.

**Sections, fixed and in this order.** The summary lists only what changed since the bookmark; what still needs a person is the “needs you” list above it. Each section shows a count and its rows; an empty section shows “none”, so silence is visibly silence.

| Section | What is listed |
| --- | --- |
| Changed in control | Overrides placed, released and expired; outside overrides first seen; stop switches tripped or reset; deployments that changed mode (promoted, held, rolled back, parked) |
| Equipment and devices | Devices down and back; points that went stale and stayed stale; cases closed, with re-test pass or fail |
| Schedules | One-offs and holiday changes affecting today and tomorrow; schedule edits and who made them |
| Configuration | Model revisions published; alarm rules changed; grants changed (shown only to those who may read the audit trail) |
| Agents | Shown only with AI on: agents’ proposals waiting, agent claims placed and released, refusals, suspensions |
| Shift note | A free-text note the previous person left for the next, journaled with their name |

Each row links to its subject. A person sees only rows they may read. “Mark as seen” moves the bookmark to the newest entry shown; it never moves on its own, so a summary is not lost by opening the page in passing. The node builds the summary from the journal in one operation, so an API client gets the same list.

### Site summary

Story S17’s single-site scorecard is one page for the Viewer role and up, built as a report so it can be exported. Every figure states its period and its basis. It serves two people (owner decision of 2026-12-21, AIO-4, persona P12): the owner, who opens it about once a month, and the facility manager, who answers for the budget, the contractors and the complaints and opens it most days, often on a phone. “Facility manager” is a persona, not a role: that person usually holds the Operator role, and is the one alarm routes name as responsible for the site. The page reads top to bottom, stacked on a phone in the same order: the status sentence, the “needs you” list, the tiles, fixed and verified, then times per company.

**Always the whole of what the reader may read** (design lead, 2026-12-21, AIO-240). The status sentence and the “needs you” list cover every place the reader may read, whatever place the left rail has selected, so a trouble elsewhere is never hidden by a filter. The tiles, fixed and verified and times per company follow the rail, and say which place they show. A reader whose scope is narrower than the site reads “In the places you can see:” before the sentence.

**Status sentence** (design lead, 2026-12-21, AIO-240). The node picks it from fixed text by the table below, never with a model. The first row that holds opens the sentence, and the other rows that hold follow in order, three at most, then “and more below”. A count closes it: “4 items need someone; none is late.” It says “normally” only when no other row holds.

| Order | When | It says |
| --- | --- | --- |
| 1 | The Stop automation switch is tripped | “Automation has been stopped since 14:10.” |
| 2 | The node is in a restricted start | “The node restarted in a restricted state and is not running automation.” |
| 3 | A Critical alarm is active, acknowledged or not, shelved or not | “2 critical alarms are active.” |
| 4 | A figure behind the sentence is not live or not known: alarms, cases, a device or network down, clock not trusted | “Not everything is known: 3 devices have not answered since 13:52.” |
| 5 | The last backup failed, or is older than its schedule allows | “The last backup failed on 3 June.” |
| 6 | A service is parked, or a High Node alarm is active | “Part of the node is not running: schedules.” |
| 7 | A High alarm is active, or an item on the Now list is late | “1 high alarm is active.” or “2 items are late.” |
| 8 | The Stop agents switch is tripped | “Agents have been stopped since 14:10.” |
| 9 | None of the above | “Running normally.” |

The switches, the restricted start, the backup and the node’s own state concern the whole site, so every reader sees rows 1, 2, 5, 6 and 8 whatever their scope. When the browser itself is not live, the page’s “not live” band replaces the sentence.

**“Needs you”** (design lead, 2026-12-21, AIO-240). At most five rows from the Now page’s list, late items first, then items nobody has taken. Each row says what it is and where in plain words, who is on it (the owner of the alarm or case, or the work item’s assignee and, from v0.9, its company), and when it is due or how late it is. A row opens the item, and a link opens the full list with its count. Nothing is acknowledged or changed here.

**Landing** (design lead, 2026-12-21, AIO-557). An Owner lands here. Anyone may choose a page they can use as their own landing page in personal preferences, which is how a facility manager with the Operator role lands here. If the person can no longer use the page they chose, the next rule of “Which page a person lands on” applies.

| Tile | Figure | Basis |
| --- | --- | --- |
| Attention | Open alarms by priority; oldest unacknowledged | Alarm service |
| Faults | Open cases by severity and age; cases closed verified this month | Fault service |
| Watched | Share of equipment with at least one live fault rule that answers; live rules without an answer; rules in trial | Coverage report |
| Overrides | Open overrides, the oldest, and any without an end date | Override register |
| Comfort | Occupied hours each zone spent outside its setpoint band, by building, with coverage | History rollups over zones that have both a temperature and a setpoint; a zone without both is counted as not measured, never as comfortable |
| Energy | This week against last week, only where meters are bound; the same rules as a closed month (“The month as a record”) for a week that is part measured and for a reader who may not read every meter | History; no baseline and no normalisation in the first release |
| Node | Last backup, update state, disk headroom, uptime | Node health |

**Fixed and verified.** Each fault case closed with a passing re-test in the period: the equipment, the rule in words, its hours in fault and the re-test date. Cases closed without a passing re-test, and cases dismissed, are counted apart and never listed as fixed. From v0.11 a row also shows avoided energy and cost, but only where the fault service computed them from this building’s own measurements (AIO-344). Otherwise it shows the card’s published range, labelled as a population estimate, as [fault-detection.md](fault-detection.md) requires (principle 7), and a range is never added into a total. A row with neither shows its hours only.

**Times per company** (v0.9 Notify, AIO-947). From work items, for each company ([alarm-handling.md](alarm-handling.md), “Companies”): the items opened, done and still open; the time to respond; the time to fix; and the faults that came back inside the recurrence window. The rest of this list is the design lead’s, 2026-12-21.

- **Where the clock starts.** At Sent for an item that goes to an outside system, because Sent means that system confirmed it; at Open for every other item. The wait from Open to Sent is shown on its own line as the site’s, so a webhook that was late is never charged to the company.
- **Where it stops.** Time to respond ends at In progress. Time to fix ends at Done, and a second figure ends at the passing re-test where the item came from a fault case. In progress and Done set by an outside system, or by a person of the company being timed, are labelled “as reported”, since nobody at the site confirmed the work; only the re-test is the node’s own finding.
- **What is missing says so.** An item that never reported In progress reads “not reported”, never as a fast response. A time across a gap in the node’s clock is left out and counted.
- **Not a fix.** Cancelled items, and items whose case was dismissed, are counted apart and are in no time.
- **Several items on one case.** Each item counts for its own company up to Done. The re-test time and a fault that comes back count for the company of the last item done before the re-test. An item whose company changed counts for the one it has when the month closes; its history keeps the change.
- **Figures.** The median with its count. With fewer than three items there is no median: the items are listed by id, equipment and times, never by title.
- **Rows.** Site staff are one row, and items with no company are counted apart. It ranks and scores nobody.

**Who sees which company** (design lead, 2026-12-21, AIO-947). A reader whose company is Site staff sees every company’s row in their places. Any other reader sees only their own company’s row and a “needs you” row’s company only when it is their own; a reader with no company sees none. The rule is one filter under every read, not in the page. Who may set a company, and who may grant Site staff, is in [alarm-handling.md](alarm-handling.md), “Companies”.

#### The month as a record

The page shows the current state and any closed calendar month (AIO-946). The rest of this section is the design lead’s, 2026-12-21.

- **Built once, for the whole site.** The node builds a closed month once and stores that one document. It never builds one per person or per scope.
- **Filtered at every read.** The document holds rows, each with its place, equipment and company ids, and no total. One function in `kelva-alarms` reads it for a **reader**: the places they may read and their company. It drops the rows that reader may not have, applies the company rule above, and adds up the rest, so no total ever counts a hidden row; an energy total that would need a hidden meter gives no number instead (“Energy” below). Nothing else opens the document. The catalog operation in `kelva-api` calls it for the page, the link in the email, the JSON and CSV export, a script and an agent, with the reader the permission check worked out for that request. The email calls it in the same crate, with the reader a small trait returns for a person at the moment of sending; `kelva-node` wires that trait to the same permission check, so both roads get the same answer. An agent with a sponsor reads within its own grants and its sponsor’s scope and company. The answer names the stored document’s digest and says when it was filtered.
- **When a month closes.** One hour after the month ends in site time, by the housekeeping job rule of [schedules-calendars.md](schedules-calendars.md) (“A job catches up once”): it waits for a trusted clock, and a node that was off closes each missed month at its next start, oldest first. That is an exception to the job rule, which runs a missed job once: each month is its own job. The document and the journal entry `report.closed`, with the month and the digest, are written in one transaction.
- **It never changes.** It carries when it was built, the site time zone it was built in and its coverage. Late samples, a span marked invalid afterwards, lost time found later and a new site time zone do not edit it. A case that reopens in April counts as reopened in April; the March report still lists it as fixed in March.
- **Its sentence describes the month, not the present.** “In June 2026: 3 critical alarms, 12 faults fixed and verified, 4 still open. Automation was stopped for 4 hours. As of 1 July, 01:00.” It is not stored: the read makes it from fixed text and the rows that reader may have, so its counts match what they see. Whole-site facts (switches tripped, restricted starts, failed backups, time the node was off) are rows every reader gets. It never says “normally”.
- **Nothing measured is not zero.** A month or a tile with no data reads “not measured”. The first month starts at the day the node did, and says so.
- **Energy** is this month against the month before, read at the close and marked “not sealed”. The energy ledger seals 7 days after the month ends ([metering-energy-emissions.md](metering-energy-emissions.md)), so the energy report of v0.11.1 is the figure of record and the two may differ. The rules are those of the energy pages ([metering-energy-emissions.md](metering-energy-emissions.md), “The energy pages”), so the two never disagree on how a figure is shown (design lead, 2026-12-21, AIO-946). From v0.8.1 the measured share is the coverage of the rollups; when the ledger arrives at v0.11.1 the tile takes it, and the figures, from the ledger. A period with less than 95 % of its energy measured shows the measured part, says so, and is compared with nothing. Two months of different length are compared only with that said. A reader who may not read every meter under a total gets no number for it and is told that it includes meters outside their access.
- **Text in it.** Equipment, place and rule names as they were at the close. It holds no work item title, note or other free text, and no person’s name or id. A company is held by id and named when it is read, so a name that is erased is gone from every month.
- **Where it lives.** A content revision, named by its SHA-256 and found by month, in the node store and in both kinds of backup bundle, never in the site export. It is kept until a person writes a retention rule. A read checks the digest: a document that does not match is refused with a typed error and raises a Node alarm, and is never shown or rebuilt in silence.
- **Bounds, proposed.** 20,000 rows and 4 MiB a month. A section over its share is stored as totals per building and company; a reader whose scope is narrower than a building then reads “too many rows to show” for it.
- **Who builds it.** `kelva-alarms`, which owns work items and the monthly alarm report. It reads cases, coverage, rollups, overrides and node health through small traits it declares and `kelva-node` wires, so the services stay siblings, and its notification module reads the document without a port.

### Audit reader

Story S18 needs “who changed what, when, under whose authority, including agents”. Two readers serve it, in two places.

- **Changes on this thing.** Every page of equipment, point, schedule or rule shows its changes: the journal entries for that subject, for anyone with Read. On equipment they are in History in Building and in Changes in Engineering; the other pages have a “changes” tab.
- **The audit trail.** For anyone with Read audit: filter by person or agent, kind of act, subject and time; each entry shows the acting principal, the sponsor for an agent, the session’s origin (on site or through the site link) and the linked proposal or plan. The chain check result is shown at the top: intact, or the first broken sequence number. Export as JSON lines or CSV through the report view.

## Stop switches, proposals, agent activity and the assistant

### The two stop switches on screen

Both switches sit in the header of every page for anyone who may trip that switch, including on a phone and in a session through the site link, as AIO-15 decided. Pressing one never acts at once: it opens a confirmation sheet that says what it will undo, read from the node a moment before.

| Switch | The sheet lists | Then |
| --- | --- | --- |
| Stop agents | Agent claims that will be released, by equipment; agent-made schedule one-offs that will be removed (AIO-183); agents' open proposals that will be withdrawn (owner, 2026-12-21, [agent-tools.md](agent-tools.md)); the count of agent runs, the shadow runs that agents started and nobody has taken over, and the request rate they add, which go on unless the person ends them here; the count of remarks and look-agains that will end ([assistant-and-operator.md](assistant-and-operator.md)); agents that will drop to level 0 | One press to confirm. The header turns to a red band on every page: “Agents stopped by (name) at 14:02” |
| Stop automation | Everything above, plus Demand, Request, Sequence and Schedule claims that will be released; points whose behaviour on loss is Hold, which keep their value; that people can still command | Same, with its own band |

The sheet shows counts first and the full list behind them, so a large site does not turn the confirmation into a scroll. While releases are paced out, the band shows progress (“312 of 480 released”). Resetting is not in the header: it is an administration page that needs the Administrator right and a fresh sign-in, and it shows what will resume before it does.

### Proposals inbox (v0.11)

The inbox lists proposals waiting for a person who may approve them, newest first, with the proposer and expiry. Each opens as a diff the node built from the plan: target, current value, proposed value, bound, expiry and predicted outcome. The proposer’s own words appear once, in a box marked as the proposer’s untrusted note. The person approves, edits (which makes a new plan under their own grant) or rejects with a reason. Nobody sees an approve button on their own proposal. Proposals stay in the inbox with AI off and with the agent gone, but Stop agents withdraws the ones agents made ([agent-tools.md](agent-tools.md), “Stop agents and open proposals”). Two agents that propose the same act share one row with both reasons, and approving one closes the other as replaced. A proposal whose agent is suspended, disabled or stopped by AI off says so on its row.

### Agent activity (v0.11)

One page per agent, for people who may read it: its kind (sponsored or standalone), sponsor, autonomy level and scope; claims it holds now with leases counting down; write budget used this hour; recent refusals with their rule codes; proposals it made and their outcome; its remarks, with how many people found useful and not useful, and its look-agains; suspension state. Undo is one action from where a change is shown: release an agent claim, or revert an agent’s schedule one-off, both under the viewer’s own rights.

### The assistant panel (v0.11, with AI on)

The assistant is a separate optional process that connects as an agent sponsored by the signed-in person (AIO-18, AIO-161). In the workspace it is one side panel.

- **Present only when it can be.** The panel and its button exist only on a site with AI on, for a person allowed to use it, while the assistant process is connected. On a site with AI off there is no trace of it.
- **Labelled.** Everything it writes carries an “Assistant” label, the records it cites as links, and its confidence in words. Its text is never placed inside a point display or a report, and inside a page section only as a labelled remark on Now ([assistant-and-operator.md](assistant-and-operator.md)) or the labelled paragraph of a brief.
- **No authority in the panel.** The panel can create proposals and nothing else that changes the building; approve, acknowledge, shelve, promote and the stop switches are never rendered inside it. Its proposals go to the same inbox as any other.
- **No dead ends.** When the assistant cannot answer or is unreachable, the panel says so and links to the manual tool: the “why” panel, search, the trend view or the summary.
- **Untrusted text.** Device and proposer text reach the assistant marked untrusted (AIO-18), and the panel shows quoted field text as plain text.

## Phone layout, units, language, time and accessibility

### Phone layout for the technician

Story S07: open an equipment page on a phone at the unit and see live values, trends and active faults. The phone gets the same workspace, laid out for a narrow screen, not a second application (owner question 3).

- **What a phone does in full.** Now, the attention list with acknowledge and notes, search, equipment, space and point pages, the “why” panel, a single-pane trend, case pages with “fix claimed” and notes, comfort calls from v0.5.2, overrides from v0.6, My visit from v0.9, and both stop switches.
- **Approving a proposal on a phone** (owner, 2026-12-21, AIO-243, v0.11). A person may approve an agent’s or another person’s proposal on a phone when the act is one the phone already offers directly, such as an override or a one-off schedule change. The diff, the right needed and the sign-in rules are the same as on a large screen. Any other proposal can be read and rejected on a phone, and says it is approved on a large screen. Editing a proposal is a large-screen task whatever the act. With no connection the approve control is disabled and says why.
- **What a phone shows read-only.** Floor plans (pinch to zoom), reports (with export), schedules (a one-off can be added; the full editor is a large-screen task).
- **Layout.** One column; the left rail becomes a drawer; the side panel becomes a full-screen sheet below the header and the status band; touch targets at least 44 by 44 CSS pixels; the header keeps the attention counter and the stop switches and folds the rest into a menu.
- **Installable, with no offline building data.** A web manifest lets a technician add the workspace to the home screen. A service worker caches the application’s own files only, never building data. The guide shares the browser’s storage with the workspace, so the service worker’s own script carries the SHA-256 digest of each file it keeps, and it checks a kept file before it answers with it. It answers with the bytes it checked, and sets the content type, the workspace’s policy, the opener policy and `nosniff` itself. The entry page comes from the node whenever the node answers, the kept one only when it does not. A file that is missing or fails the check is fetched once; when that one differs too, the node’s answer goes through as it is and is not kept. It takes no messages from pages, and leaves `/help/` and the sealed PDF frame alone (design lead, 2026-12-22, AIO-362). When the node cannot be reached the phone says so with the time of the last good contact, and shows nothing as current. What the person typed is kept, as the next section says.
- **Reaching the node.** On site the phone reaches the node over the site network, which keeps working when the internet is down (S09). Sign-in when the identity provider is unreachable is AIO-177’s to state; its draft keeps open sessions and recommends opt-in linked local credentials per person. Its listener certificate proposal lets a phone trust the node once from a QR code, so the phone sees no browser warning.

### My visit

Decided (owner, 2026-12-21, AIO-945), for v0.9 Notify, when work items arrive. A service visit touches jobs, overrides, checks and notes that live on different pages, and nothing asked a technician about their own overrides before they left. My visit gathers one person's part of those records on one page, phone first. It keeps no copy and is not a second register.

It opens from a button on Now and from the person menu, for the Technician role and up. It is a page of Building, in the rail under Look after, at `/visit`.

| Part | What it lists | What a person can do there |
| --- | --- | --- |
| My jobs | Open work items assigned to me or to my role, by due date, then place | Open the work item, move its status, add a note |
| What I still hold | My overrides, maintenance and out of service marks, alarms I shelved, open captures, Toolbox write mode and routing sessions, each with where and until when | Release, end or extend, one at a time, through that act's usual plan and right |
| This visit | My notes, photos, checks and other acts since the visit began, and the count of unsent input | Open or add |

**The node lists what is held.** One read returns everything a person holds, so a service added later appears here without a change to the page. An item leaves the list only when the node says it ended.

**The visit is a window, not a record.** It starts at the person's first sign-in or act of the day, in site time, and never before their last finish. The person can move the start back by up to 7 days, a constant, which covers a visit across midnight or one nobody finished.

**Finish visit** asks about each thing still held: release it now, or leave it until its end time. It releases nothing by itself, and a person may finish with things held. Something held “until released” has no end, so it is shown first and Finish needs a separate confirm that names each one. It warns about unsent input. While the page is not live, Finish is disabled. Finishing writes one journal entry of the kind `visit.finished`, a workspace kind and not an alarm one, with the person, the window, the last journal sequence covered and the report's digest.

**The visit report** (AIO-298) opens in the report view, with JSON, CSV and print. It lists the person's acts from the audit trail, with their outcomes, and what they left held with each end time. An act the report does not know by kind is listed under “Other”, never dropped. A person reads their own report; another person's needs Read audit. To a reader without Read audit the report names nobody else: where another person's act belongs beside theirs, such as the witness of a test write or who assigned a work item, it says “another person”. A late item, typed during a visit and received after its finish, belongs to the next report, so a report never changes once made. The first release does not send it by email.

### Unsent input on a phone

Decided (owner, 2026-12-21, AIO-935): the phone keeps a person's own unsent input when the signal drops, and sends it later with both times. Plant rooms often have poor signal, and typing an observation twice is how observations stop being recorded. The rule against offline data was about building values, which can look current when they are not; a person's own words cannot. It arrives at v0.7.1 Commission with point checkout, the first page where a person types at the equipment.

**What may wait.** Four kinds, a closed list checked in one place: an observation, an instrument's reading, a note and a photo. A photo belongs to one of the other three and is sent after it, with the id the node answered; the page makes it smaller first ([file-store.md](file-store.md), “Images”). An observation, a reading, a note and a photo are each an ordinary API call with a key and a time typed; the node knows no special “late” call.

**What never waits.** Commands, test writes, releases, acknowledgements, approvals, sign-offs, the stop switches and every change to configuration. Each needs the node's answer at that moment, so with no connection its control is disabled and says why. A write that left a phone late could move equipment nobody is watching.

**What is stored.** In the browser's storage for the node's own address: the node id, the person, the subject's id and the name shown for it, the run and step for an observation, the kind, the text or image, the unit, the time typed and an idempotency key made at that moment. No value, trend, alarm or API answer is stored, and no token. An item is sent only to a node that answers with the same node id, since an address can come to mean another box.

**How it is sent.** Items send by themselves, oldest first and one per request, once the page is live and the same person is signed in. Only an open page sends: the service worker holds no item and there is no background sync, so nothing leaves the phone while nobody is looking. The person sees each result, accepted or refused with its reason, and what an accepted item did: judged, kept as a note, or could not measure. An “Unsent” count in the header opens the list at `/unsent`, where each item can be sent, edited or discarded. An item leaves the list only when the node confirms it or the person discards it.

**What the workspace checks first.** The guide at `/help/` shares the browser’s storage, so a script there could change an item or add one, and the workspace would send it under the person’s name. The workspace therefore treats what it finds in the storage as input from outside: only the four kinds with the fields listed above, checked before sending, never a command ([node-lifecycle-security.md](node-lifecycle-security.md), “The guide's own content security policy”).

**The key** is scoped to the person, so one person's key never answers another's call. The record on the node holds it, so a repeat after a lost answer makes no second record, however late it comes. The same key with a different body is refused, as for every call ([api-agent-interface.md](api-agent-interface.md)). So an item that was never sent, or that the node refused, may be edited, and an edit makes a new key and a new time typed. An item that was sent and got no answer may have arrived, so it is locked: the page sends it again unchanged and offers no edit until the node answers, and discarding it says that it may already be recorded.

**Two times.** The node stores the time it received the item and, beside it, the time typed as the phone claimed it. Audit order always uses the first. The page shows both when they differ by more than 1 minute. The page also sends how far the phone's clock stood from the node's at the last contact before the item was typed and at sending. The node corrects the typed time by that, and marks it uncertain when the two differ by more than 5 seconds.

**On arrival** the node checks rights, the subject and the origin of the delivering session as for any call; nothing the phone says about where or when changes that. It writes the ordinary journal entry of the item's kind, with both times, so the journal needs no kind of its own for a late one. A refused item stays on the phone with the reason, and its text can be copied.

**A late item changes no decision.** A late observation is a note on its record and never judges a run or qualifies a point. A late reading is judged from history and never replaces a check the node received before it. Both rules, with their tests, are in [engineering-commissioning.md](engineering-commissioning.md) (“Late readings”, “On a phone”). A late note or photo is only ever a note or a photo.

**What the node accepts.** The phone's own limits are a courtesy; the node keeps its own, and each is a typed refusal: text of at most 4,000 characters, a photo within the file store's limits, one item per request, at most 60 items a minute for one person, and a typed time at most 30 days old and at most 2 minutes ahead of the node after the correction above. The numbers are guesses. While the node's own clock is not trusted it accepts the item and marks the typed time uncertain.

**Limits on the phone.** 100 items and 100 MB per person and node (guesses). These limits, the 1 minute, the 5 seconds and the bounds above are constants, not settings. At a limit the page says so before the person types more. Input belongs to the person who typed it: anyone else who signs in on that phone sees only that another person has unsent input, never the text. A session that ends keeps the items. Signing out asks first, and signing out anyway deletes them. A browser may clear its storage by its own rules, and WebKit's browsers do so for a site left unused, so the page asks the browser to keep it and never calls an unsent item saved ([WebKit storage policy](https://webkit.org/blog/14403/updates-to-storage-policy/)). A lost phone can expose what its owner had not yet sent, and no more than that.

### Units

Every value arrives from the API with its unit. The workspace converts to a display system: the site’s “units of display” setting (AIO-17) by default, overridable per person (owner question 4). The first release offers two systems, SI and US customary, with a few per-quantity choices a person may set: temperature in °C or °F, airflow in L/s, m³/h or cfm, pressure in Pa or inH₂O. An absolute temperature and a temperature difference convert differently, and the point’s meaning says which it is. A value typed in a dialog is converted back to the point’s own unit before the node plans it, and the plan shows both.

### Language

The first release is in English. Every string the workspace shows sits in a message catalogue from the start, and numbers and dates are formatted by the browser’s `Intl` with the site’s locale, so a translation is a catalogue file and not a code change (owner question 4). Text that comes from the site (names, labels, notes) and from devices is shown as written. Right-to-left layout is not in the first release.

### Time

Every time is shown in the site’s time zone with its abbreviation (“09:42 CST”); hovering shows UTC. A remote engineer in another zone sees site time, labelled, because the building runs on it. Recent times read as “4 min ago” with the absolute time on hover. Day and week charts follow the site’s calendar, including days of 23 and 25 hours. The time zone database version the node runs is shown on the node page (AIO-56).

### Accessibility

The target is WCAG 2.2 level AA for every screen in the first release (owner question 5). Its working rules:

- Colour is never the only signal: priority, quality and control level each have a word or a shape too, and floor plan markers print their value.
- Everything works by keyboard, with visible focus, a skip link and shortcuts for search and the attention list.
- Contrast of at least 4.5 to 1 for text, in light, dark and a high contrast theme; palettes for value colouring are checked for the common forms of colour blindness.
- Live regions announce new Critical alarms and outcomes of writes; nothing else updates the reader on every sample.
- Motion is reduced when the person’s system asks for it; nothing flashes more than once.
- Automated checks run on every component in the gate; a manual keyboard and screen reader pass happens at v0.12 before the tag.

## Front-end build and browser safety rules

### Building blocks

The scaffold already pins React 19.3, Vite 8.4, TypeScript 7.1 and Vitest 5.1 in `web/`. The note proposes a small set of libraries beside them; each is a candidate to confirm against licence and size when its build issue starts, and none is a design dependency.

| Need | Candidate | Licence and version read from npm, 2026-12-19 | Why |
| --- | --- | --- | --- |
| API calls | The generated TypeScript client (AIO-141) | Kelva’s own | One schema with the node; drift fails the gate |
| Routing by id | TanStack Router | MIT, 1.171.0 | Typed routes and search parameters |
| Reads and caching | TanStack Query | MIT, 5.108.9 | Request state and refetch; the stream feeds it |
| Accessible controls | React Aria Components | Apache-2.0, 1.23.0 | Headless, keyboard and screen reader behaviour done |
| Styled parts | shadcn/ui on the React Aria base (`shadcn init --base aria`) | MIT, 4.24.1 (read 2026-12-20) | Owner decision of 2026-12-19: components copied into `web/` and restyled to the [workspace theme](workspace-theme.md) |
| Styling | Tailwind CSS | MIT, 4.3.5 (read 2026-12-20) | Its theme is generated from the theme's `tokens.json` |
| Icons | lucide-react, plus Kelva's equipment glyphs | ISC, 1.94.0 (read 2026-12-20) | The icon set the theme was drawn with |
| Long lists | TanStack Virtual | MIT, 3.15.4 | Render and subscribe only to visible rows |
| Charts | uPlot | MIT, 1.6.32, no dependencies | Small and fast for long time series |
| Live 3D equipment view | React Three Fiber 9 on Three.js | MIT, 9.8.2 and 0.188.0 (read 2026-12-22) | One component per part; loaded only with a picture ([equipment-views.md](equipment-views.md)) |
| Drawing a page of a PDF | pdf.js (`pdfjs-dist`) | Apache-2.0, 6.5.438 (read 2026-12-22); some files in the package have other licences | Runs only in the sealed frame, loaded when a person picks a PDF (“A page of a PDF as the picture”) |
| Message catalogues | Lingui | MIT, 6.13.0 | Compile-time catalogues; small at run time |

The base parts (buttons, inputs, menus, tabs, dialogs) are shadcn components, copied into `web/` rather than installed as a kit, so only what is used ships. The shapes here (point display, badge, attention row) are Kelva’s own, built on React Aria and styled from the same tokens. The [workspace theme](workspace-theme.md) holds the tokens, the part contracts and the screens they are drawn from. The application ships in the node binary; a size budget for the first load (a proposal: 400 KB compressed) is checked in the gate. The 3D code and the part kit sit outside it, with limits of their own, and so does the PDF reader, which loads only with a PDF.

### Browser safety rules

The workspace commands equipment, so its client rules are checked by lint and tests, not left to review.

1. **Plan, then commit.** Every write dialog calls the plan operation, shows its result, and commits with the plan token. No write is sent without a plan the person saw.
2. **No optimistic writes.** A write shows “pending” until the node reports applied, shadowed, refused or failed. The value shown is always the device’s, read back.
3. **No stale value looks live.** The “not live” rule in the shell, and the age rule in the point display.
4. **Text is text.** Device, site and proposer text is rendered as text; raw HTML insertion is banned by lint. Untrusted fields keep their marking from the API.
5. **A strict content security policy** served by the node: scripts and styles only from the node itself, no inline script, no `eval`, no third-party origin. Images only from the node, which is where floor plans come from. Frames only from the node, where the sealed PDF page is the one page that lets itself be framed (“A page of a PDF as the picture”). The guide at `/help/` has a policy of its own, which no page of the workspace ever gets ([node-lifecycle-security.md](node-lifecycle-security.md), “The guide's own content security policy”).
6. **Nothing in the browser decides authority.** The workspace hides what a role cannot do, as AIO-17 says, but every check happens on the node; the tests include a client that shows a hidden action and is refused.
7. **Sessions** use the node’s cookie with the settings AIO-17 and AIO-177 fix. The workspace stores no token in browser storage. It keeps no building data there either, and a person's own unsent input is the only content it does keep (“Unsent input on a phone”).

## With AI off and with AI on

**AI off.** Every screen in this note works, and none has a gap where AI would be. The Now page, the “why” panel, search, reports and the attention list are fixed logic over records the node keeps. On a site with AI off the workspace shows no assistant button, no Agents page and no Agents row in the summary.

**AI on.** The assistant adds speed at a few points and authority at none.

| Screen | AI off (complete) | AI on (adds) |
| --- | --- | --- |
| Now | The “needs you” list, with proposals between people from v0.11; “since you were last here” from the journal | Agents’ proposals and labelled remarks as rows of the list (v0.11); a labelled paragraph above the summary, citing rows (the morning brief, S14) |
| “Why” panel | Control, logic, timeline and lineage tabs | A labelled explanation in the assistant panel, citing the same records |
| Attention list | Order, counts, detail, response steps | Grouping by likely cause and a suggested next step, labelled; it may add a note and propose, never acknowledge or shelve |
| Search | Names, ids, classes and the filter language | A question in words, answered with links to the pages and points it used |
| Cases | Card diagnoses and playbook | A ranked diagnosis with evidence links, labelled |
| Changes | Override dialog, schedule editor; from v0.11 the inbox, with proposals between people | Agents’ proposals in the same inbox, approved by a person (S15) |
| Reports | The report view | A narrative summary beside the report, never inside it |

The rules from the AI-optional note hold on every row: AI output is labelled with its evidence and confidence, proposals look like diffs, undo is one action, and an AI panel that cannot answer links to the manual tool. Core tasks keep their direct controls so skills stay current and an outage is routine.

## Failure cases the tests must cover

A screen that misleads an operator is a hazard as real as a wrong write. Each case is a required component or end-to-end test, named for the scenario.

| Case | Required behaviour |
| --- | --- |
| The stream drops for 40 seconds | “Not live since” band; every value greyed with its age; no colouring by value; resumes from the sequence number and clears |
| A point was never read | Shows “never read”, never 0 or blank |
| A sample turns stale while the page is open | Quality word and age appear on that value only; the rest stay live |
| An override dialog is open while someone else overrides the same point | The commit is refused because the plan moved; the dialog shows the new plan; nothing is sent |
| A write is refused, or applied but shadowed | The display shows the outcome and the level in control; no new value is drawn |
| A write fails at the device | “Failed” with the device code; the value shown is the read-back |
| The signal is lost while an item is being sent | The item stays, locked, and is sent again unchanged; the node holds one record |
| The same key arrives twice, or with a different body, or from another person | One record and the first result; a refusal; and an unrelated call |
| An observation arrives after its step has closed | Kept as a note; the verdict and the point's qualification do not move |
| A late pass arrives after a failed sensor check, or a late failure after a pass | The earlier received check stays current; the point says “check again” |
| A reading typed on site is sent over a remote session | Refused with the reason and kept on the phone; accepted later from a local session |
| A second person signs in on the phone | They see that another person has unsent input, never its text, and none of it is sent |
| The phone's clock is wrong, or changes while items wait | The typed time is corrected or marked uncertain; an uncertain reading judges nothing |
| The browser clears its storage | The count goes to zero and the page never claims the items were sent |
| The item limit is reached | The page says so before more is typed; nothing older is dropped |
| Finish visit while not live, with unsent items, or with something held until released | Disabled; a warning with the count; a confirm that names each one |
| The person’s role lacks a right but a crafted request sends it | The node refuses; the workspace shows the refusal; nothing changes |
| Device or proposer text holds markup, script or 10 kB of text | Rendered as capped plain text; no element created from it |
| A floor plan upload is SVG, 40 MB, or not an image | Refused on the node with a reason; nothing stored |
| A photo is refused because the file store is full | The record it belongs to is saved; the page says the photo was not, and a photo waiting on a phone stays there |
| A PDF is picked in a browser that does not keep the sealed frame apart, or where the check cannot tell | No byte of it reaches the frame; the message asks for a picture; the picture upload works |
| A PDF is damaged, encrypted, endless, oversized or unpacks to 2 GB | Refused, drawn within the limits, or stopped by the clock with its own message; the stop switches answer all the while |
| The PDF reader floods the page, answers twice or after a cancel, or gives a false page count or a bitmap of a wrong size | The channel closes at the first one; nothing of it is drawn |
| The PDF reader gives a wrong answer of 1 GB | The gate in the frame stops it; the page's process does not grow by it |
| The page is too busy for the check of the browser | It tries up to five times; if none passes, the message says that Kelva could not check, not that the browser is unsafe |
| The sealed frame does not answer the stop, or tries to leave for another host | It is removed after 1 second, and no other PDF opens until a reload; nothing reaches the other host |
| A document is opened | It downloads and opens in the person's own reader, never inside the workspace |
| A floor plan marker’s point is removed by a model publish | Marker shows “point removed”; nothing else on the plan moves |
| 300 alarms arrive in a minute | List stays responsive; counts correct; one announcement, not 300 |
| Shelved alarms are filtered away | The shelved count stays visible and non-zero |
| The node does not count shelved, suppressed or out of service alarms yet | Each count reads “not available”, never 0 |
| A fault case with no posted alarm is in a bulk selection | It cannot be selected; the selection says how many rows it left out and why |
| A value in a sorted summary table goes stale | Its cell says so and the row stays put; the next sort puts it last |
| A favourite’s equipment is removed, or leaves the person’s grant | The pin goes with one notice that does not name it |
| Stop agents is pressed on a phone through the site link | The sheet lists what it undoes; one confirm trips it; the band shows on every open page |
| A remote engineer in another time zone | Every time in site time, labelled; hover shows UTC |
| A daylight saving day | Day charts span 23 or 25 hours with no duplicated or missing bucket |
| A temperature difference displayed in °F | Converted by 1.8 only, never with the 32 °F offset |
| A value typed in °F into a °C point | Converted before the plan; the plan shows both units |
| The assistant process stops mid-answer | The panel says unavailable and links the manual tool; nothing else on the page changes |
| AI is off for the site | No assistant, Agents page or agent summary rows anywhere. Proposals stays, for those between people and any that an agent left open |
| The site summary’s status sentence with each row of its table holding on its own, and with rows 1, 3 and 5 together | That row’s text; the worst first; never “normally” in any of them |
| The site summary with one building chosen in the rail and a Critical alarm in another | The sentence and “needs you” still show it |
| The site summary read by a contractor, on the page, through the link, by export, by the API and by an agent the contractor sponsors | Only their own company’s row, and totals that count no other row |
| A contractor with no company, or an owner’s person limited to one building | No company row; that building’s rows and totals only |
| A stored month: late samples, a span marked invalid, a case reopened, the site time zone changed | The document and its digest do not change |
| The clock is not trusted at the turn of the month; the node is off for three months | Nothing closes until it is trusted; three months are closed at the start, oldest first, each with its coverage |
| The first month after install, and a month with no data | It starts at the first day of the node; “not measured”, never 0 |
| Energy in a month 94 % measured, on either side of the comparison; a reader who may not read one meter under the total | The measured part, marked, and no comparison; no number, and the reason |
| A person’s chosen landing page after their grant for it ends | They land by the next rule, with no error page |
| A stored month whose digest fails on read | A typed error and a Node alarm; nothing is shown |
| A work item titled with a person’s name | The title is in no report and no export |
| A webhook that confirmed two days late | The two days are the site’s line, not the company’s |
| “Since you were last here” over a range with no entries | Every section shows “none”; the bookmark does not move until marked seen |
| A rename of equipment while a saved trend view uses it | The view still opens, showing the new name |

## Open core line

Everything in this note is open core, under the decision that every single-site service is open: the shell, the generated pages and templates, floor plans, the point display and “why” panel, the attention list, case and override screens, trends and saved views, the report view and its exports, the Now page and summary, the site summary, the audit reader, the phone layout, the proposals inbox and the assistant panel’s frame.

Reserved for a paid portfolio service, and not built in the open repository: a portfolio console across sites, cross-site scorecards and rankings, organisation-wide audit, and a hosted remote workspace relay (the self-hosted relay stays open, as decided for FS-29). The drawn graphics editor that follows the first release is open, like the rest of FS-15. Commercial products reach the workspace’s data through the public API only, as decided in AIO-18.

## What this asks of the engine, library, drivers and other notes

Engine, library and protocol stacks: nothing. The workspace reads only through the node’s API. Page templates are Kelva’s own data keyed by Brick class, so the library is not asked for presentation fields. The live logic view uses the engine’s inspection calls that the sequence deployment note already relies on.

Other Kelva notes and their issues:

| Note | What this note needs from it |
| --- | --- |
| API and agents (AIO-18) | Catalog operations the workspace calls and nothing private: search over the published model; one equipment page read that returns the page’s facts in one call; the “why” query as an operation; the journal summary for a range with a per-person bookmark; per-person layout choices, favourites and saved trend views (AIO-484, v0.8.1); the equipment summary read (AIO-938, v0.5.1); floor plans and markers; one report document shape shared by every report kind. Stream topics already cover samples, events, claims, deployments, proposals and model changes |
| Command authority (AIO-15) | The “why does this output have its present value” query as a read any caller may run; the stop switch “what will this undo” as a dry run of the stop |
| Alarms and events (AIO-10) | The attention list as one read; a journal read by subject for the changes of a thing; a shift note as a journal entry kind |
| Configuration and identity (AIO-17) | Per-person display preferences (units, time format, theme) beside the site’s units of display; floor plans, markers and shared views in the configuration export and the backup bundle; presentation edits recorded in the audit trail |
| Sequence deployment (AIO-31) | The frame receipt and live logic view reads, by point, for the logic tab |
| Schedules (AIO-56) | The site timeline as what Schedules opens on, and the equipment timeline as the Timeline tab of the “why” panel, both as built in AIO-107 |
| Fault detection (AIO-16) | Coverage and trial reports in the shared report document shape |
| Histories (AIO-55) | Nothing new: the raw, aligned and rollup reads cover trends and the comfort tile |
| Engineering and commissioning (AIO-176) | Builds on this shell, the point display, the “why” panel and the report view; owns the engineering sections and the handover report’s content, and the sequence editor, which is edit mode of the shared graph canvas ([graph-views.md](graph-views.md), on @xyflow/react with dagre layout); the logic tab and live logic view use the same canvas in live mode rather than drawing the graph a second time |
| Lifecycle and security (AIO-177) | The content security policy and cookie settings the node serves; sign-in when the identity provider is down, which the phone layout depends on; the stop switch reset page with the rest of administration |

## Screen inventory by milestone

Each milestone adds the screens its kind of risk needs and nothing earlier: reading at v0.5, fault cases at v0.5.1, one list and the comfort call log at v0.5.2, people writing at v0.6, finding faults in the field at v0.7, commissioning at v0.7.1, schedules at v0.8, daily operation at v0.8.1, telling people at v0.9, sequences at v0.10, drawing and rolling out programs at v0.10.1, agents at v0.11. Milestones are as Linear holds them on 2026-12-22. Issue labels W and N refer to the follow-up list below; AIO numbers already exist.

| Milestone | Screens | Issues |
| --- | --- | --- |
| v0.3 Collect to v0.5.1 Faults | At v0.4: the sign-in pages, outside the frame (AIO-1246; owner, 2026-12-24). To v0.5: shell, left rail with the place tree and systems view, search; point display; “why” panel control and source tabs; site, building, space, system, equipment and point pages; attention list with alarms; alarm detail; trend views; report view; Now page with “since you were last here”; phone layout and home screen install. At v0.5.1: the mode switch (AIO-773) and Engineering's tree; a unit's Values and Changes views; case lists, case page, coverage and trial reports; equipment summary tables; Drivers with each network's scan, review and enable; drafts and publish; Model with its classification review | W1 to W9, N1 to N3, AIO-95, AIO-773, AIO-938, AIO-1341 |
| v0.5.2 Install | Attention list and Now with cases joined; the Occupants page with the open comfort calls and the resolved ones by filter, the form to log one, and a call’s page; the space page with its comfort calls and “log a call” | AIO-959, AIO-1252 |
| v0.6 Command | Override dialog and register; Stop automation in the header with its sheet; the stop switch reset page, under Site node in Engineering | W10, W11, AIO-815 |
| v0.7 Diagnose | Networks are added and edited on Drivers, with the toolbox's network and device tools; the shared graph canvas, read-only, with the networks map; the “why” panel's logic tab and live logic view for fault rules; the case page's “Why” tab; in Engineering, a unit's Logic and Logs views and the tree arranged by logic | AIO-311, AIO-803, AIO-877, AIO-878, AIO-879 |
| v0.7.1 Commission | Open work, which Engineering opens on instead of Drivers; a unit's Links view; the readiness board; the guided Add a device flow; the shelve and out of service dialogs, with the shelved, suppressed and out of service lists; point checkout on a phone, with the line on Now and Open work that leads back to an open run | AIO-250, AIO-251, AIO-254, AIO-891, AIO-939, AIO-1336 |
| v0.8 Schedules | Schedules, which opens on the site timeline; schedule editor with following schedules, 14 day preview and the equipment timeline tab; Ending soon across every window kind (schedules note, amended 2026-12-20); maintenance and out-of-use marks | AIO-107, AIO-522, AIO-329 |
| v0.8.1 Operate | Floor plans; saved trend views and favourites; people, roles and grants, settings pages and personal preferences, the node page, sessions and access windows, the audit reader; the “why” panel's Lineage tab; the site summary with its report; the findings report; comfort calls grouped by space and kind, resolved as a group (requests and the Occupant requests settings page follow at v0.16 Tenants, AIO-962 and AIO-1000) | AIO-775, AIO-557, AIO-545, AIO-564, AIO-523, AIO-880, AIO-484, W12, W23, N4, W13, AIO-946, W21, AIO-924, AIO-331 (it reads what AIO-325 builds) |
| v0.9 Notify | Alarm rule editor with the rule test; the attention list grouped during a flood; the shift handover sheet; the office alarm screen, once designed; who was told, on the alarm page; My visit with its report; the work item sheet, opened from an alarm, a case, equipment or a point | AIO-488, AIO-441, AIO-987, AIO-440, AIO-940, AIO-525, AIO-945, AIO-298, AIO-944 |
| v0.10 Sequences | The logic tab and live logic view for sequence claims; operator view of deployments (mode, evidence level, divergence report); the live picture of air handlers and terminal units, in 3D and flat | W14, W15, W22 |
| v0.10.1 Engineer | The “How it is meant to run” view; in Engineering, the sequence editor with replay, the written sequence, the values sheet, where a program runs with its roll out, the logic sheet and the trend review ([engineering-workflows.md](engineering-workflows.md)) | AIO-941, AIO-881 to AIO-884, AIO-1073, AIO-1078 to AIO-1082 |
| v0.11 Agents | Proposals and the assistant’s remarks on Now, with what it will look at again (AIO-1256); proposals inbox; agent activity; Stop agents with agent claims, schedule one-offs and open proposals in its sheet; assistant panel | W16, W17 |
| v0.11.1 Energy | Energy: Overview, Meters, One meter and Emissions | AIO-975 to AIO-978 |
| v0.11.2 Harden | The Security page | AIO-943 |
| v0.12 First release | Updates and backups; accessibility audit, phone pass on real devices, size and speed budgets, screenshots for the guides | AIO-774, W18 |

After the first release (FS-15, Next): the Savings pages (AIO-1007), drawn graphics editor, zone regions on floor plans, lobby displays, time-lapse replay of a past period, dashboard builder, translations, PDF and scheduled reports (FS-16), except the monthly site summary by email, which comes at v0.9 (owner decision of 2026-12-21, AIO-948; the release is Linear's). Owner question 6 confirms the three that the gaps review proposed to move.

## Owner decisions needed

Each goes to the owner as one decision card with the recommendation below, in this order. The answer column is updated as each is answered.

| # | Question | Recommendation | Why | Answer |
| --- | --- | --- | --- | --- |
| 1 | How is the workspace organised? | By place (site, building, space, equipment, point) with a Now page as home; alarms, cases, overrides, schedules and trends are lists that follow the place | Operators and technicians think in places; a device or component tree is the engineer’s view and lives in AIO-176 | Decided 2026-12-19: by place, with a Now home page |
| 2 | How are floor plans and shared trend views edited? | Live, as presentation edits: journaled, kept as numbered revisions, Engineer right for floor plans and Operator right to share a view; not through the site model’s draft and publish | They change what people see, never what the node does; the alarm rule decision set the same pattern | Decided 2026-12-19: live, journaled, with revisions |
| 3 | What does the technician use on a phone? | The same web workspace, responsive and installable to the home screen, with no offline building data | One codebase and one set of tests; a native app doubles the work and an offline copy can show stale values as current | Decided 2026-12-19: same workspace, installable, no offline data. Narrowed 2026-12-21 (AIO-935): the phone also keeps the person's own unsent input, never building data or a command |
| 4 | Which units and languages does the first release show? | Units from the site setting, overridable per person; English only, with every string in a catalogue so a translation is a file | Mixed crews and remote engineers need their own units; translations wait for a site that needs one | Decided 2026-12-19: site units + personal override, English with catalogues |
| 5 | What accessibility target does the first release meet? | WCAG 2.2 level AA on every screen, checked automatically in the gate and by hand at v0.12 | Public buildings and schools often require it in procurement, and it is far cheaper built in than retrofitted | Decided 2026-12-19: AA on every screen, checked |
| 6 | Do lobby displays, time-lapse replay and the dashboard builder move after the first release? | Yes, to Next with the drawn editor | Generated pages and the Now page cover the operator’s daily need; these three add surface without a v1 story behind them | Decided 2026-12-19: all three to Next |

## Follow-up implementation issues

Cut in Linear on 2026-12-19, all in Backlog: W1 AIO-228, W2 AIO-229, W3 AIO-234, W4 AIO-235, W5 AIO-236, W6 AIO-230, W7 AIO-231, W8 AIO-232, W9 AIO-233, N1 AIO-224, N2 AIO-225, N3 AIO-226, W10 AIO-237, W11 AIO-238, W12 AIO-239, N4 AIO-227, W13 AIO-240, W14 AIO-241, W15 AIO-242, W16 AIO-243, W17 AIO-245, W18 AIO-246. AIO-95 is rewritten to point at this note’s alarm list section and loses its own design note step; AIO-107 is unchanged.

| Id | Issue | Project | Milestone |
| --- | --- | --- | --- |
| W1 | Workspace shell: frame, left rail with the building and systems view, addresses by id, search box, role-aware sections (the sign-in pages come before it, at v0.4, AIO-1246), the stream client and the “not live” rule, catalogues, units and time display, themes, accessibility checks and size budget in the gate | Web workspace | v0.5 Watch |
| W2 | Point display in three sizes and the “why” panel: control and source tabs | Web workspace | v0.5 Watch |
| W3 | Generated pages: site, building, space, system, equipment and point, with templates for the fifteen library kinds and a generic template | Web workspace | v0.5 Watch |
| W4 | Fault case lists in two orders, the case page, and the coverage and trial reports | Web workspace | v0.5.1 Faults |
| W5 | Trend views: honest drawing, context overlays, layouts, export (saved views were split out as AIO-484, v0.8.1 Operate) | Web workspace | v0.5 Watch |
| W6 | Report view: tables with units, sort and filter, JSON and CSV export, print style | Web workspace | v0.5 Watch |
| W7 | Now page and “since you were last here”, with mark as seen and the shift note | Web workspace | v0.5 Watch |
| W8 | Drivers pages: each network's scan, review and enable, as AIO-8 decided | Web workspace | v0.5.1 Faults |
| W9 | Phone layout pass: drawer, sheets, touch targets, web manifest, application-only service worker that checks what it keeps and leaves `/help/` alone | Web workspace | v0.5 Watch |
| W19 | Unsent input on a phone: four kinds, sent once, both times kept (AIO-935, added 2026-12-21) | Web workspace | v0.7.1 Commission |
| N1 | Workspace read operations in the catalog: search, equipment page read, the “why” query (layout choices, favourites and saved trend views were split out as AIO-484, v0.8.1 Operate; the equipment summary read comes with AIO-938, v0.5.1 Faults) | API and agents | v0.4 Serve |
| N2 | One report document shape and the report operations that use it | API and agents | v0.4 Serve |
| N5 | Input typed earlier, on the node's side: key, both times, the bounds and typed refusals the four calls share (AIO-982); each record's issue uses it (AIO-929 readings, AIO-252 observations, and AIO-872 notes at v0.8.1) | API and agents | v0.7.1 Commission |
| N6 | One read of everything a person holds, across claims, marks, shelves, captures and sessions, with where and until when (AIO-983) | API and agents | v0.9 Notify |
| N7 | The visit window, `visit.finished` and the visit report built from the audit trail (AIO-298) | Site services | v0.9 Notify |
| N3 | Journal summary for a range, per-person bookmarks and the shift note entry | Site services | v0.5 Watch |
| W10 | Override dialog with plan preview, write outcomes, and the register page | Web workspace | v0.6 Command |
| W11 | Stop switches in the header: confirmation sheet with what each undoes, the band, release progress | Web workspace | v0.6 Command |
| W12 | Floor plans: upload, markers, colour by value, revisions | Web workspace | v0.8.1 Operate |
| N4 | Floor plan storage: image checks, markers, revisions, configuration export and backup | Site model | v0.8.1 Operate |
| W13 | Site summary for the owner and the facility manager; the audit reader was split out as AIO-523, v0.8.1 Operate | Web workspace | v0.8.1 Operate |
| W20 | My visit: my jobs, what I still hold, this visit, Finish visit (AIO-945, added 2026-12-21), with the work item sheet (AIO-944); its report is N7 | Web workspace | v0.9 Notify |
| W21 | The findings report on screen: choose cases, preview, write the words, issue, and the list of issued reports (AIO-999, added 2026-12-21); the document itself is AIO-924, Site services | Web workspace | v0.8.1 Operate |
| W23 | A page of a PDF as the floor plan picture: the sealed frame, the check of the browser, its limits and refusals, page choice, crop and preview (AIO-1066, added 2026-12-22) | Web workspace | v0.8.1 Operate |
| W14 | The logic tab and live logic view for sequence claims (fault rules come at v0.7 Diagnose with AIO-878); the operator’s deployment view. The attention list with cases joined was split out as AIO-959, v0.5.2 Install | Web workspace | v0.10 Sequences |
| W15 | Equipment part definitions and the flat drawing for air handlers and terminal units (reshaped 2026-12-22) | Web workspace | v0.10 Sequences |
| W22 | The live 3D equipment view (AIO-1063) from the part kit (AIO-1061), after the tablet test (AIO-776, v0.7 Diagnose); added 2026-12-22 | Web workspace | v0.10 Sequences |
| W16 | Proposals inbox, agent activity, one-action undo, agent lists in the Stop agents sheet | Web workspace | v0.11 Agents |
| AIO-1256 | Remarks and proposals as rows on Now, the line under the list, the look-agains, and the person’s preferences for them (added 2026-12-24) | Web workspace | v0.11 Agents |
| W17 | Assistant panel: presence rules, labels, citations, no dead ends | Web workspace | v0.11 Agents |
| W18 | First release pass: accessibility audit, phone on real devices, size and speed budgets, guide screenshots | Web workspace | v0.12 First release |

## What was checked and what was not

Read on 2026-12-19:

- The accepted notes for command authority, sequence deployment, fault detection, schedules, histories, configuration and identity, and API and agents, searched for every screen and display rule they name; the alarm note in full; the personas and stories, the AI-optional note, the first release plan, the gaps review and the loose ends document.
- Linear: AIO-175 with its comments (the owner’s graphics decision, the Request level and the Stop agents decision), AIO-95, AIO-37, AIO-73, and the open issues of the Web workspace project.
- kelva at 7859e9d: the `web/` scaffold pins React 19.3.1, Vite 8.4.4, TypeScript 7.1.2 and Vitest 5.1.2.
- open-control-library at 86cc2ac: the fifteen point dictionaries in `points/` and the fields of a row (Brick class, unit, role, 223P pattern); no presentation field.
- npm registry: version and licence of each candidate library in the build table.

Not checked:

- The WCAG 2.2 text. The target and the 4.5 to 1 and 44 pixel figures are from working knowledge and are confirmed in W1 and W18.
- Any library’s real size in this build, or React Aria’s fit with the point display; each is a candidate until its issue measures it.
- Whether procurement at the kind of site aimed at first (a school or an office) requires a named accessibility level.
- The stream’s real caps and heartbeat; the 2,000 points and 15 seconds are AIO-18’s guesses, and the “not live” rule follows whatever the stream sets.
- How a technician’s phone reaches the node on a real site network; that depends on AIO-177’s listener and certificate choices.
- Any operator: no screen here was shown to an operator or technician. Operators first use it at the pilot, v0.12 First release (owner, 2026-12-21), so the pilot needs an operator with time for it and room to change screens afterwards. *Amended 2026-12-23:* the owner took the pilot out of the plan (AIO-1137). At v0.12 a person works through an operator’s day on the simulated site, best one who did not build the workspace (design lead). That is not evidence from a building’s own staff, and the release notes say so. The need for an operator with time, and room for changes, moves to the first real site.
