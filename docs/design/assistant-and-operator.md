# Design note: the assistant comes to the operator (AIO-1253)

Status: written by the design lead on 2026-12-24. Design only: nothing here is built. The owner decided that
day that from v0.11 Agents the assistant's findings and proposals stand on the Now page, and that it may
interrupt a person only within rules. Everything else is the design lead's, and every number is a starting
value for the bench and the first sites to correct. It works inside the [agent tool set](agent-tools.md),
[agent experience](agent-experience.md), [operator workspace](operator-workspace.md) and
[notifications](notifications-escalation.md) notes and gives no agent a new right.

## Summary

An operator who has to go and look for what the assistant found has one more place to watch, not one less.
So what it found stands in the list they already work from, and it is quiet unless waiting would cost
something.

| Topic | Rule |
| --- | --- |
| Where it speaks | In rows on Now, in the node's order, never above an alarm. One about an open alarm, case or proposal stands inside that row |
| When it speaks | At two set times a day, in the node's own briefs. Between them only for one of four reasons, which the node checks where it can |
| How often | One message for one cause, none again without a new fact, 3 to a person in any 24 hours |
| Who sends | The node, by its own routes. Between briefs a message holds only the node's words. An agent sends nothing and picks no person, channel or time |
| What it watches | "I will look again on Thursday" is a record with a time that a person can see and remove |
| Silence | The node counts what the assistant looked at and says when it last looked, so quiet never passes for all well |
| AI off | Now, the alarms and both briefs are whole. Nothing on the page says that something is missing |

## What stays as it is

- **Alarms never pass through the assistant.** They leave by the routes of
  [notifications-escalation.md](notifications-escalation.md), at the same moment with AI on, off or broken.
  Nothing here delays, folds, rewords, reorders or counts one. The part that plans them reads no remark.
- **Agents never acknowledge, shelve, mute or decide who is told** ([alarm-handling.md](alarm-handling.md),
  "Bounds").
- **A proposal is still answered by a person** who holds the right, by the rules of the inbox.
- **The panel is where a person asks.** This note is about what comes without being asked.
- **A notice that an agent turns on** in the list of the person it works for is another matter, settled in
  [agent-tools.md](agent-tools.md). It is a standing subscription; what follows is about single messages.

## Two records

The word "finding" already means a fault rule's result and a commissioning finding, so the record has its
own name. On screen it is simply a row labelled "Assistant".

### A remark

A **remark** (`rk_`) is something that an agent wants a person to know. It is a ledger record in the node
store, in `kelva-base` beside the journal, as a job is, so it outlives the process that wrote it, and the
message check in `kelva-alarms` ("Beside alarm planning, never in it") can read it. Subject and kind together
are its **cause**. It holds one **line** for each agent that wrote about that cause.

| Field | Rule |
| --- | --- |
| Subject | One id that the agent may read: a point, equipment, space, device, network, alarm, case, comfort call, schedule, claim or proposal |
| Kind | One of `comfort`, `equipment`, `data`, `energy`, `schedule`, `own_act` |
| Line: headline, detail | 120 and 600 characters, plain text, web addresses and markup removed |
| Line: records | 1 to 10 ids that the headline rests on. With none it is refused |
| Line: confidence | In words: likely, possible or unsure |
| Line: reason to interrupt | None, or one of the four below with its facts |
| Line: written by, end | The agent, the run that wrote it, and when this line ends |

- **Who may write one.** A standalone agent at level 2 or above, whose grant lets it read the subject and
  every record it cites. A sponsored agent works for one person and tells that person, so its remark is
  refused.
- **One open remark for one cause.** The same agent writing again changes its own line. A second agent adds a
  line under its own name. There is one row, whoever wrote.
- **No agent can silence another.** Each line has its own records, readers, reason and end. A reader sees the
  lines that they may read, and the row stands while one of those is left. Only the watching agent's line can
  interrupt, whoever opened the remark.
- **It joins what is open.** If the subject is an open alarm, case, comfort call or proposal, or equipment
  or a point that has one, the remark shows as one line inside that row. If such a record opens later, the
  remark moves into it. With several, it goes to the first in the node's order. It never changes the row's
  words, place, state or count. To a reader who may not see that record, the remark stands as a row of its
  own.
- **A line ends** when a person puts it away, its agent withdraws it, or 7 days have passed. All of them end
  when the subject closes or is retired, and the remark ends with its last line. How it ended is kept, as for
  every ledger record. The journal holds ids and the way it ended, never the headline or the detail.
- **When its author loses the right** to read the subject or a cited record, the line stays for the people who
  may read it. The agent can then only withdraw it, and no message goes out for it.
- **Limits.** 10 open lines for an agent and 30 on the node, of which 10 are kept for the watching agent. In
  any 24 hours an agent may write 20 new ones and make 60 changes, and a line changes at most once in 10
  minutes. Beyond one, the call is refused with `remark_limit` and the ids of its open ones. Withdrawing a line
  is no change: it never counts and is never refused.

### A look-again

A **look-again** (`la_`) says what an agent will come back to, why, and when.

- It holds a subject, a reason of up to 200 characters, up to 10 cited records, and a time from 15 minutes
  to 14 days ahead. An agent has 10 open at most and sets at most 40 in any 24 hours. The node has 30, of
  which 10 are kept for the watching agent. A sponsored agent sets one in the name of its person, and it ends
  when that person is disabled or loses the right to read its subject.
- **People see it and may remove it.** Whoever may read its subject and its records sees it. Removing it
  needs the right Acknowledge at the subject's place, or for the site where the subject has no place; the
  person who asked for it may always remove it. The agent hears of it, and may not set one for the same
  subject again for 7 days unless a person asks for it.
- **When it is due** the node hands it to the watching agent ("Who does what"), which answers it: fine, or a
  remark. If nobody takes it within an hour it is **missed**, and Now says so in the node's words: "The
  assistant did not look at AHU-3 again at 14:00, as it said it would." The line stays until somebody with
  that right dismisses it. If the watching agent may no longer read the subject, it is missed at once, and
  the line says why. Several that were missed, as after a weekend without the model, are one line, "The
  assistant did not look at 12 things again, as it said it would". It opens the list, and one act dismisses
  those on the screen that this person may dismiss.
- **Which clock.** Within one run of the node, the boot clock. The screen shows the time of day that this
  comes to, so a corrected clock changes the time shown and not the wait. One that fell due while the node
  was down is handed over at the start. After a restart the node waits until it knows whether its clock can be
  trusted. If it cannot, every open one is handed over at once, since to look too early costs little. One that
  is answered early stays open and is handed over again at its time.

Both are written with `kelva_note`, listed by `kelva_my_work`, withdrawn with `kelva_cancel` and followed as
one more topic of `kelva_watch`. No tool is added. People read and remove them over the same HTTP operations
that the workspace uses.

## Rows on Now

"Needs you" keeps its order: alarms and cases by priority, then what is due within the hour, then what is
due today. Two kinds of row join: proposals, with AI on or off, and, on a site with AI on, remarks for people
whose role has the assistant. The Proposals section of the workspace, too, exists with AI on or off, because
people make proposals to each other.

| Row | Who sees it | Where it stands | Its action |
| --- | --- | --- | --- |
| A proposal, an agent's or a person's | Whoever may approve it, never its author | Within the hour or today, by the time it expires. One that expires later stands in a last group, "When you have time" | Open: the same diff and the same answers as in the inbox, on a phone by the rules of AIO-243 |
| A remark | Whoever may read its subject and every record that one of its lines cites | If the node has confirmed a time in it, by that time. Otherwise in "When you have time", oldest first | Open, and put away |

- **"When you have time"** has a heading only while it has a row. It shows 5, then "and 3 more", which opens
  them all. The Attention page has no such group: there a remark shows only inside the row that it joins.
- **Labelled, and not only by colour.** Each row says "Assistant", its confidence and its records as links.
  The node's facts and the assistant's words never share a sentence.
- **Not in the counters.** The header counts alarms and cases, as before.
- **Nothing moves under a finger.** While the pointer, the focus or a finger is on the list, a new assistant
  row waits behind a line that says "1 more from the assistant". Alarm rows come in as they do today.
- **Putting a remark away** asks one thing, "useful" or "not useful", and either answer closes it for
  everybody. The act names each line with the version that was on the screen, and closes those and no others.
  A line that was added or changed since stays open, and the page says so and shows the new text. It needs
  the right Acknowledge at the subject's place, or for the site where the subject has no place, and the
  history names who did it. If two people do it at once, the first answer counts and the second person is
  told so. The answers show as two counts on the page of each agent whose line it was. They change no right,
  level or limit by themselves.
- **What was put away stays away.** No agent may open a line about that cause for 7 days without a new fact.
  It is refused with `remark_closed`, and may still put a note on the case or the alarm. For opening a line
  again, a reason is measured against the next begin or end of the site's hours, never against a person's
  time. The one exception to the 7 days is
  the watching agent, once, if none of its own lines about the cause was put away in that time. So a person
  closes the same thing twice at most, and nobody silences the watching agent by what another agent wrote. A
  line that the person could not see stays open. Naming another watching agent gives that one its one time
  too. An agent can still come back under another kind or about a neighbouring point. The 20 a day bound that,
  and the counts on its page show it.
- **A cited record that is gone** shows as "no longer there". One that this reader may not see hides that line
  from them, so that a headline does not tell what the record would not. With no line left there is no row.

### The line under the list

One line, written by the node and shown only where a watching agent is set:

> The assistant looked at 41 things since 07:00 and has nothing for you. Last look 10:40. It will look again
> at 3.

- **The number is the node's own.** The node keeps, for the watching agent, when it last read each open
  alarm, case, comfort call, equipment and device, at most 5,000 of them. Every 15 minutes it saves those
  that changed. A reader's line counts only what that reader may read. "Since" is their last set time, or the
  start of the node while its clock is not trusted. It says "looked at", never "all is well": the node knows
  what was read, not whether it was understood.
- **When it is not looking**, the line says that instead: "The assistant has not looked since 08:10" after 3
  hours without a read within the site's hours for it ("Who does what"), or the state that
  [assistant-process.md](assistant-process.md) gives it. Outside those hours it says "Last look 15:50. The next
  round is at 07:00".
- **What was held.** "2 more waited, because today's 3 messages were used", with the rows marked.
- "It will look again at 3" opens the list, each with its time, its reason and a control to remove it.

## Two set times

A person has two set times, the start and the end of their day. The start is their Digest time, 07:00 as
shipped. The end is a new preference, 16:00 as shipped, both in the site's time zone. They belong to a
person, not to the site, so people on different shifts each have their own.

**No agent learns a person's set time.** On a site with one operator it would be that person's working day,
and it would go to whatever model the site uses. The node alone uses it. An agent does see when somebody puts
its remark away or acknowledges an alarm that it may read; that is so for every record that people act on.

At a set time the node can send its brief. The morning brief exists from v0.9. This note adds an **end of
day brief**, built in the same way without a model: what still needs somebody, what ends or falls due before
the next morning, and who is on call tonight. With AI on, both have a section "From the assistant": its open
remarks and proposals, what was held since the last brief, and the line above. With nothing to say, the
section is that one line, and without a watching agent it is then left out. While agents are stopped, it says
so and since when. The end of day brief may have a labelled paragraph too, as the morning brief does.

**The node never asks for a paragraph at a person's time.** The watching agent writes one in its rounds before
the site's hours begin and end. A brief takes the newest one, with its time, if this reader may read every
record that it cites. Otherwise it goes without.

**A brief in full form holds the headlines,** labelled and cleaned like that paragraph, never the detail. It
goes by email. By push, and in the minimal form, a brief has only a count.

A person who has neither brief turned on still has set times. The node uses them for the checks below, since
that is when they are taken to open Now.

## When it may interrupt

Between set times the node sends a message for a remark or a proposal only when all of this holds.

### One of four reasons

| Reason | What the agent gives | What the node checks |
| --- | --- | --- |
| **It cannot wait.** It gets worse, or can no longer be fixed, before the next set time | A point and a limit that the node holds: an alarm rule's, a fault rule's, or a room's heating or cooling setpoint. Or a time that the node holds with a state that it ends or spoils ("A time and its state") | The point is good and fresh, with at least 3 samples in the last 30 minutes and 15 minutes between the first and the last. The line fitted to them by least squares reaches the limit before the person's next set time, and, for a room's setpoint, while the room is occupied by its schedule. Or that time comes before the next set time and the subject is still in that state |
| **An answer runs out.** A proposal expires before the next set time | The proposal, marked as worth a message | It is open, the person may approve it, and it ends before then because its lifetime does, its subject closes or a time that the node holds arrives. An earlier end that the agent chose does not count |
| **Something it did has not worked**, or something another agent on the site did | A claim, a one-off schedule change or a job of an agent, or an act that a person approved from an agent's proposal. The watching agent must be able to read it | The ledger says so: the command was not confirmed, the claim was lost to a fault, the change or job failed. A person who overrides it is not a failure |
| **It can no longer see** a network, a device or 10 or more points of what it watches | The subjects | Its own health records say the same. A right that somebody took from the agent is an act of a person, and not this |

- **A time and its state** belong together, and these are all:
  - the start of an occupied period, with equipment that serves the space and is down, under a maintenance mark,
    or held off by an override or an agent's claim that lasts past that start;
  - the end of a maintenance mark, with its equipment down or still held off;
  - from v0.15, the start of a demand event, with equipment that takes part and is down or overridden.

  A schedule's or a sequence's own "off" is no such state, and neither is an open case by itself. Both would be
  true every evening.
- **When it checks.** When the agent writes, for each person with their own set times. The message then
  waits 5 minutes, and everything on this page is checked again before it goes: the reason, the rights, the
  preference, the limits and the switches. For a proposal it checks 2 hours before the end, so that somebody
  who has just read their brief is not told twice.
- **Not confirmed means held.** The remark stays on Now, its row says "the node could not confirm the
  reason", and it goes into the next brief.
- **The agent is not told** whether a message was held or sent, to whom, when, or why not. From the answers it
  could read a person's set times and quiet hours. People see the reason on the row.
- **On its own judgement.** Not everything that cannot wait has a limit or a time. For the first reason
  alone the agent may say that it is a judgement. The message then says that the node has not checked it,
  and a person gets at most 1 such message in any 24 hours, inside the limit of 3.
- **Not what an alarm already said.** If the person has had an alarm notice for the same subject, or for the
  device or network it hangs on, while that alarm is open, no message goes.

### And the limits

- **Only the watching agent.** A line or proposal by any other agent stands on Now and interrupts nobody.
- **Only people who turned it on.** "Let the assistant interrupt me" is off as shipped. Only the person
  turns it on; an Administrator may turn it off for them. No agent may propose it, and a restore brings it
  back off. Turning it off drops what is waiting. While it is off, a row that would have gone out says so
  once, with a link to the preference.
- **Its own quiet hours.** Turning it on asks for the hours in which the assistant stays quiet, and offers 22:00
  to 06:00. The person may say none. These hours hold only the assistant's messages. The person's quiet hours
  for alarms are another preference, which this one never changes: whoever says that the assistant should be
  quiet at night has not said so about alarms.
- **Who, among them.** The people responsible for the place, found as for an alarm route; if none of them
  has it on, those with the Operator role who do, for that place. Each must be able to read the remark with
  all it cites, or to approve the proposal, and have a role with the assistant. If that is nobody, it waits
  on Now. It never escalates and never reminds.
- **One message for one cause.** A person gets another about the same subject only for a **new fact**: the
  subject, or a record that was cited then, changed state in the journal since, or a different one of the
  four reasons is now confirmed. A change that an agent caused does not count, or it could cite its own
  proposal and withdraw it. Only the failure of its act does, by the third reason. Other words, another kind
  and newly cited records are no new fact either, so an agent cannot make one.
- **3 to a person in any 24 hours** (a setting, 0 to 10; 0 turns interruptions off for the site). A person
  may set a lower number for themselves. What comes up for that person during the 5 minutes of waiting goes
  in the same message and counts once.
- **Quiet hours of both kinds hold it,** on call or not, and it goes into the next digest. The exceptions for
  alarms do not apply.
- **Not during a flood.** While `alarm.flood_on` stands, every one is held until it is off, then checked
  again.
- **Never in an alarm's way.** In the outbox it ranks below every alarm notice. It is not counted toward a
  person's rate digest, so it cannot push an alarm into one. "Beside alarm planning, never in it" has the rest.
- **Never late.** The outbox tries an alarm for 24 hours. Here every attempt, on every channel, repeats the
  checks, and the row ends at the time that the message names or at the person's next set time, whichever comes
  first. A push carries that end, so a phone that was off does not show it afterwards. What was not sent is in
  the next brief.
- **Without a trusted clock nothing goes.** The node could tell neither the next set time nor the quiet
  hours. Everything waits on Now and is checked again once the clock is trusted. For alarms it is the other
  way round: they go early rather than late.
- **Which clock.** The 24 hours, the 7 days and every other span here run as leases do
  ([command-authority.md](command-authority.md), "Which clock a lease runs on"). After a restart the counts
  come from the stored deliveries, and until the clock is trusted each still counts and each wait still
  runs.

### Beside alarm planning, never in it

The planner of alarm notices is one loop with one durable cursor, so a slow check inside it would hold up the
next alarm. The same holds for the sender of a destination, which takes its rows in order. The checks on this
page therefore run in a supervised part of their own, the **message check**, with a cursor of its own and 5
seconds for each check.

- Alarm planning reads no remark and waits for no check. A check holds no write transaction while it reads; its
  result is one short write.
- **No sender runs a check or waits for one.** The message check repeats the checks before every attempt, and
  then releases the row for that one attempt. A release lasts 1 minute and carries the journal
  number of the last stop or AI off. The sender only compares these two, and a row whose release is over goes
  back to the message check.
- For each destination the assistant's rows have a sender of their own, so an attempt that hangs at the mail
  relay holds up no alarm behind it.
- A check that is late counts as not confirmed, and the message is held.
- While the outbox is at its cap, no row is written for the assistant. The planner drops those that wait in it
  before it folds any other notice, in its own write. They are in the next brief.
- If the part ends or is given up, messages for the assistant stop, and the line under the list says so. Alarms
  go on.

### What the message says

Push or email, as the person chooses, push as shipped. Never a paging service, a webhook or a shared list.

The node writes it, from the subject's name, the reason and the facts it checked:

> Assistant: AHU-3 supply air may pass its 62 °F limit at about 11:40, before your 16:00 brief. Open Now.

**Between briefs the agent's own words never leave.** They wait on Now, labelled, behind a sign-in. A judgement
reads "The assistant thinks that this cannot wait: AHU-3. The node has not checked it." Points and conditions
are named by their class, in the node's words.

**The minimal form** goes to a person of an outside party, and on every channel that the site marked minimal.
It holds the site's short name, "The assistant has something for you" and the link.

### The name in it

A name is text too, and a steered agent at level 4 could rename a unit and then write about it. So the rules
for a name are strict:

1. **A person published it.** The name is the one in the published site model, and a person published the last
   change of the name itself. A later change to something else on that equipment, by whomever, takes nothing
   away. Where an agent drafted the name and a person published it, it counts as the person's. The device's own
   object name, description, state text and message text are never used, so a device that renames itself changes
   no message.
2. **It is clean.** Markup, line breaks and whatever lies outside the field-text classes of `kelva-base` are
   removed, and it is cut to 40 characters.
3. **Otherwise a neutral name stands there:** the released class in the node's words, "an air handler", or "a
   device" where there is no class. The same when the name holds a web or mail address, or 7 or more digits in
   all, in any script and whatever stands between them. A place name is added only if it passes the same rules.
   The message still goes, and Now shows the full name. A site whose names are long numbers, such as
   `B01-L03-VAV-0312`, always reads "a VAV box", so the setting of the watching agent shows how many names
   would be replaced, and why.
4. **Other subjects.** An alarm or a case gives the name of its equipment, never the alarm's own text. A
   comfort call gives the room, never the caller. A proposal gives the kind of act and the equipment, never its
   title or reason.

What stays possible: up to 40 characters that a person published as a name without looking stand where the name
stands, inside the node's own sentence. **Alarm messages have no neutral name,** because whoever gets one must
know which unit it is ([notifications-escalation.md](notifications-escalation.md), "Message forms"). So an
agent that may publish a rename can put up to 80 characters of its own, a telephone number included, into the
next alarm message about that unit. A site should know this before it gives an agent that right.

### When the assistant itself falls silent

Somebody who relies on being told must hear when nobody is watching. If the watching agent has not been
ready for 30 minutes, and nobody stopped it on purpose, the node tells those who turned interruptions on:
"The assistant is not watching since 14:02. Alarms work as always." It goes once in 24 hours at most, keeps
to quiet hours and to a trusted clock, ends unsent at the person's next set time, and does not count toward
the 3. When the assistant is back, only Now says so. Stop agents, AI off and a disabled agent are acts of
people and send none.

## Who does what

To a person there is one assistant. Behind it are two roles, and the node knows them only as agents.

| | Alarm watch | Front desk |
| --- | --- | --- |
| Works for | The site, as a standalone agent under its own grant | The person who asked, within their rights |
| Speaks | In remarks, notes and proposals | In the panel, when somebody asks |
| Remarks | Writes them | Explains one when asked. Writes none: it tells the person |
| Look-agains | Sets its own, and answers all that fall due | Sets one when the person asks for it, marked with their name |
| May interrupt | Yes, within the rules above | No |
| If it is missing | No new remarks, and the line under the list says so. The panel still answers | No panel. Rows, briefs and messages go on, and every row links its records |

**The watching agent** is a setting: the one standalone agent whose remarks may interrupt and who is handed
what falls due. An Administrator names it, as an authority change like the rest of its group; none is set as
shipped. Naming another, or none, drops the messages that wait, and what falls due goes to the new one. The
remarks of the old one stay. Without one, remarks and proposals of other agents still show on Now, there is
no line under the list, and a look-again is refused with `no_watching_agent`. One for a subject that the
watching agent may not read is refused too, with `not_readable_by_watching_agent`. Front desk then tells the
person that it cannot come back to it, and links the manual way: a follow-up date on a call, a snooze on a
case, a work item.

**Alarm watch comes at v0.11,** no longer v0.12 (owner, 2026-12-24). Beside what
[alarm-handling.md](alarm-handling.md) gives it, it wakes when a case opens or is tested again, when a
comfort call is logged, when a look-again is due, and for its rounds.

**The hours for its rounds** are a setting of the site, beside the watching agent: 07:00 to 16:00 as shipped,
in the site's time zone. An Administrator sets them, and they belong to no person. They may run past midnight
or be the whole day, for a site with a night shift. A round comes every 2 hours within them, 30 minutes before
they begin and 30 minutes before they end, with at most one in an hour. Whatever else wakes the role does so
at any hour. A person whose set time lies outside these hours gets the brief as always, with the time of the
last look in its line.

A round goes over the open alarms and cases, calls without an answer, equipment that runs when nobody is in,
and its own earlier acts. The assistant package holds this as the role's configuration, and reads the hours
from the node. Its ceiling stays level 2, so the third reason is mostly about an act that a person approved
from a proposal, or one of another agent.

Its suite plays the operator's day of the closing tests, with the assistant on: what it should say, what it
should keep to itself, and a bad alarm hour in which it should be quiet.

## Stopping

| What happens | Remarks | Look-agains | Messages waiting |
| --- | --- | --- | --- |
| Stop agents, Stop automation | All agents' end, with the cause "agents stopped" | End | Dropped |
| AI off for the site | End, and Now shows no trace of them. Proposals stay, an agent's marked with its state ([agent-tools.md](agent-tools.md), "Stop agents and open proposals") | End | Dropped |
| The assistant turned off for a role | Stay, unseen by people who have no other role with it | Stay, the same | Dropped for them |
| The agent suspended, disabled or expired, or its level below 2 | Stay until their end, marked with its state | Its own end | Dropped |
| A person is disabled | Not affected | Those they asked for end | Dropped for them |
| An update or a restart | Stay | Stay | Checked again, then sent or held |

A dropped or held message is in the journal with its reason. Nothing comes back by itself when agents run
again.

**A stop holds across a crash.** The switch lives in the command ledger and these records do not. So every
read, every write and the sending of every message compares the record with the last trip, by its number in
the node's one journal, as an approval does ([agent-tools.md](agent-tools.md), "Stop agents and open
proposals"). A remark, a look-again or a message from before the trip is ended even if its own row has not
been closed yet, and while the switch is tripped a new one is refused. AI off is a setting and no trip, so the
comparison takes the journal entry that last turned it off as well. A message that the mail or push
service has already taken cannot be called back.

**With AI off** a person has the same list, alarms, cases, calls, proposals between people and both briefs.
The way to come back to something is the follow-up date, the snooze and the work item, and the way to be
told early is an alarm rule or a subscription. Agents save the looking, never the knowing how.

## Journal and settings

- Kinds: `remark.opened`, `remark.changed`, `remark.ended`; `look_again.set`, `look_again.due`,
  `look_again.ended`, with the agent, the person where there is one, and the cause. A message is planned,
  held, sent and received by the `notify.*` kinds that exist; `notify.planned` gains the reasons for
  holding: not confirmed, check late, limit, quiet hours, flood, outbox full, past its end, already told by an
  alarm.
- Three settings join the AI and agents group: the watching agent (none as shipped), the hours for its rounds
  (07:00 to 16:00) and assistant messages for each person in 24 hours (3, from 0 to 10; lower is safer).
- Five preferences join a person's own: end of day (16:00), end of day brief (off, on for the Operator role
  if the site says so), let the assistant interrupt me (off), the hours in which the assistant stays quiet
  (none; 22:00 to 06:00 is offered), and my own lower number of messages.

## Cases the tests must cover

- The same cause by one agent twice, by two agents, after it was put away, and after each kind of new fact:
  one row and one message. A new fact that the agent made by withdrawing its own proposal: no message.
- A second agent that adds a line citing a record the operator may not read, opens the cause first, or fills
  20 lines with two others: the watching agent's line is still written, seen and sent.
- Three agents in turn on a cause that was put away: refused. Then the watching agent: written, and after that
  was put away, refused. The same after a new fact: written.
- A line changed, and a second agent's line added, between the drawing of the row and the press: both stay open
  and are shown. A line that its agent changes at every press: the second press within 10 minutes closes it.
  A line withdrawn within those 10 minutes, and after 60 changes: withdrawn.
- A remark on equipment whose alarm opens a minute later, and closes; on equipment with an alarm and a case.
  The alarm row's words, place and count are those of a node with AI off.
- A proposal that ends in the night after a brief: one message 2 hours before its end, or none in quiet
  hours.
- Each reason, true and false, and a value that is stale, falls away from its limit or has two samples. An
  early end that the agent chose. A claim that a person overrode, and another agent's claim that failed. Three
  samples within two seconds; an evening setback that crosses a room's setpoint; tomorrow's start of occupancy
  with an open case and nothing down, and with an air handler that its schedule has off: each not confirmed. An
  override that holds it off and ends before that start: not confirmed; after it: confirmed.
- The fourth message; two within the 5 minutes; a second judgement; a person's own lower number; the setting
  at 0.
- No trusted clock, with each of the four reasons: nothing goes, and all of it is on Now. A clock that steps
  by a day in each direction.
- The offer of 22:00 to 06:00 accepted, then a High alarm at 23:00 and a Critical one for somebody not on call:
  both sent at once, as before. A message for the assistant at 23:00: held, and also held by quiet hours for
  alarms alone.
- One operator with set times of 05:30 and 14:00: nothing that an agent can read, a refusal included, holds
  either time or tells whether a message went out. Hours for the rounds past midnight, and the whole day.
- Quiet hours on call; a flood that begins between the check and the sending; an alarm notice for the same
  device sent a second before.
- The bad alarm hour with the assistant talking all through: every alarm notice arrives at the same
  simulated moment as with AI off. Simulated time cannot show a blocked loop, so also: a check that hangs, and
  one that holds a slow read of the history, while an alarm is raised; and an attempt for the assistant that
  hangs at the relay. The alarm is planned and sent before any of them ends.
- An outbox at its cap: no row for the assistant, and those in it are gone before anything else is folded.
- A row released for an attempt, then Stop agents, and then a sender that was slow for 2 minutes: not sent.
- The mail relay down from 11:00 and back at 02:00, in quiet hours and without them; a phone that is off until
  the evening; a right, a preference or a switch that changes between two attempts: nothing late goes out.
- Instructions, a web address and a telephone number in a headline and a detail. No message between briefs, no
  push and no minimal form holds anything of them. The brief in full form has the headline, labelled, without
  the address.
- An outside party's person, and a channel marked minimal, with a brief and with a message: the fixed words.
- Names: one that an agent published last, then the same after a person published a change to it, and after the
  agent added a tag; one that an agent drafted and a person published; a device that renames itself after
  acceptance; a name with a web address, with 7 digits split by slashes and letters, with digits that are not
  ASCII, with a line break, and with 41 characters; equipment without a class; a comfort call whose text names
  the caller; a proposal whose title holds an instruction. And a unit that an agent renamed, with an alarm a
  minute later: the alarm carries the new name, cleaned.
- A reader who may see the subject and not one of the cited records: no line, no message, no count. The same
  when the right ends while the row is open, and while the message waits.
- A remark by a sponsored agent, one at level 1, and one that cites a record outside the agent's grant:
  refused. Putting one away without Acknowledge at that place: refused.
- The preference turned off, the assistant turned off for the role, and another watching agent named, each
  while a message waits: nothing goes.
- The same subject under another kind and with other records cited: no second message.
- A restart between Stop agents, or AI off, and the closing of its rows: nothing shows, nothing goes.
- Look-agains: removed a second before they are due; due while the node is down; after a restart with no
  trusted clock, answered early, and again at its time; 12 missed over a weekend; taken by nobody; asked for
  by somebody who has been disabled; on a subject that the watching agent lost the right to read; with no
  watching agent.
- A restart between holding and sending, and Stop agents in the same moment: nothing is sent twice, and
  nothing after the stop.
- The watching agent gone for 29 and for 31 minutes, gone twice in an hour, and stopped by a person.
- Now and both briefs with AI off, with AI on and no watching agent, and with the assistant stopped while its
  rows are on screen: no empty heading, no dead control. With AI off a colleague's proposal is a row and stands
  in the Proposals section.
- A row that arrives while a finger is on the list, and a proposal withdrawn while its row is open.

## Options rejected

| Option | Why not |
| --- | --- |
| A page or tab of its own for what the assistant found | One more place to watch. The inbox and the agent page stay as the full lists |
| Remarks sorted among the alarms by the assistant's own priority | A model would then decide what an operator reads first |
| The assistant sends its own messages under a limit | It would choose the person, the words and the channel, and a steered one could write to a lock screen |
| No interruptions, only the briefs | What can only be fixed at ten in the morning would be read at four |
| Interruptions on as shipped | A site that is told too much turns everything off, alarms included |
| A reminder kept in the assistant's memory | Nobody could see or remove it, and it would be lost with the process |
| Learning from "useful" and "not useful" | A person could not tell why something was not said. The counts are for people to act on |

## Build order

| Milestone | Work |
| --- | --- |
| v0.11 Agents | The two records, their operations and what was looked at (AIO-1254); set times, the end of day brief, the reasons, limits and messages (AIO-1255); rows on Now, the line and the list of look-agains (AIO-1256); Alarm watch (AIO-347); the preferences page (AIO-1256) |

## What was not checked

No operator has used this and no model has been held to it. The numbers are first guesses: 3 messages and 1
on judgement, 5 minutes of waiting, 5 seconds for a check, 30 minutes of samples, the straight line, 10 and
30 records, 20, 40 and 60 writes a day, 7 and 14 days, 2 hours between rounds. Whether a straight line over
half an hour is good enough for slow equipment is for the simulated year to show.
