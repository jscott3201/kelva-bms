# Kelva design note: photos, documents and other attached files

Status: written 2026-12-21 from the owner's decisions of that day: photos are stored from v0.7.1 and equipment documents from v0.8.1 (AIO-979, AIO-980), and after a sign-off only an owner administrator removes a photo (AIO-979). The other rules and figures below are the design lead's calls, open to review. Design only: nothing here is built or measured.

## Summary

A technician's photo of a damper, a unit's manual and a floor plan are all files a person gives the node. Until now each was named in a note and none had a home. This note gives them one: the **file store**.

1. **One store, two parts.** The bytes are files in one directory, named by their SHA-256. An **attachment** (`at_`) is a row in the node store that says what a file is, which record it belongs to, who added it and when. The same manual on twelve units is twelve attachments and one file.
2. **The attachment names its record, not the other way round.** A record is complete without its photo, so a full disk or a lost signal can cost the photo and never the record. A floor plan's image and the firm's logo are the two exceptions.
3. **Images are made again, documents are never opened.** A photo is decoded and written as a new image in the limited child process, which leaves the location and the device details behind. A PDF is checked for its signature and size, kept as it came and only ever sent as a download.
4. **Files cannot hurt control.** The store has its own size limit and stops before the logs, history and journal do. It never deletes a photo or a document to make room.
5. **A removal leaves a trace.** The bytes go; the row, its digest and a journal entry stay.

## What goes in it

| File | Belongs to | Kinds of file | Right to add it | From |
| --- | --- | --- | --- | --- |
| Photo | A checkout run (`ck_`), a sensor check (`sk_`) | Image | Test write and commissioning | v0.7.1 (AIO-979) |
| Photo | A commissioning finding (`fd_`) | Image | Commissioning findings, a person | v0.7.1 (AIO-1070) |
| Photo | A note on a point, equipment, a case or an override | Image | The right to add that note, and only its author, a person | v0.8.1, with those notes (AIO-872) |
| Controller file: a backup, firmware or a configuration file | The device (`dv_`) | As the device or its maker gave it | Device backup, for a backup; Engineering write, for the rest | v0.7.1 (AIO-852, AIO-853) |
| Floor plan image | A floor plan (`fp_`) | Image | Edit floor plans | v0.8.1 (AIO-227) |
| Firm's logo | The site's Display and locale settings | Image, at most 1,000 pixels a side and 512 KB for the one the node made | Change settings for Display and locale, Administrator only | v0.8.1, with findings reports (AIO-924) |
| Nameplate photo | Equipment (`eq_`) | Image | Add a nameplate photo, because the person at the unit takes it | v0.8.1 (AIO-980) |
| Manual, drawing, submittal, balancing report, other | Equipment | PDF or image | Equipment documents | v0.8.1 (AIO-980) |
| Balancing contractor's report | A commissioning job (`cj_`) | PDF or image | Commissioning records | v0.12, with the handover package (AIO-261) |

The list is closed: a new kind of record that takes files is a change to this table. Notes on alarms and the shift note are journal entries and take none. The photo names a note by the id AIO-872 registers for it.

**One file comes in and is not an attachment:** a utility's interval or bill file, after v0.12 ([energy-baselines.md](energy-baselines.md), AIO-1003). It uses the upload routes below with its meter as the subject, under the Energy work right, at most 32 MB. It is never moved out of `incoming/`: the limited child process reads it, the answer is a draft import (`im_`) and not an attachment, and the file is deleted.

**Rights.** Each right above is a row of the rights register ([settings-and-rights.md](settings-and-rights.md)); equipment changes only through a revision, so its files need rights of their own. Reading a file needs the right to read its record, and each request checks that again, so knowing an address or a digest opens nothing. A controller file is stricter: reading one needs Device restore for a backup and Engineering write for the rest, because it can hold a controller's own passwords.

**Only a person signed in to a session** adds, replaces, attaches or removes a file, or reads its bytes. Every token is refused, on any door and at any level: an agent's, an application's and a service's, the plain bytes address over HTTP included. An agent lists attachments with `kelva_find`, for equipment, points and floor plans, and with `kelva_reports`, for commissioning records: the kind, the title, the state, the time and the role of who added it, never the person's name ([agent-tools.md](agent-tools.md), “Not for agents”). A title and the words inside a picture or a PDF are outside text, as untrusted as a device name.

Left out of the first release: video, HEIC and SVG images, office documents, search inside documents, text recognition, reading a nameplate into the model, and links to outside document systems. Exports, bundles and sealed history are files the node writes itself and have homes of their own. No attached file goes into a support bundle, only their count and size.

## The two parts

**The files** are at `/var/lib/kelva/files/<first two hex digits>/<digest>`, with no extension and no name from outside. Uploads land in `files/incoming/` first, and small previews are in `files/previews/`. `kelva-model` owns the directory and writes it from one place, so an upload and a removal of the same bytes cannot cross.

**The attachment** is a ledger record of the node store: it changes only by the transitions below and is never deleted.

| Field | Holds |
| --- | --- |
| `id`, subject | `at_`, and the record it belongs to, as an id or a parent id and ordinal |
| Kind, title, document date | The kind from the table above; the last two for documents only. A title is field text of at most 120 characters |
| Digest, media type, size | Of the stored bytes; an image's width and height too |
| Arrival digest | Of the bytes as they arrived, which differ for an image and for a controller file |
| Who and when | The person and the role they held, the session's origin, the time received and, where typed earlier, the time taken as the phone claimed it |
| Idempotency key | Scoped to the person, as for every call |
| State | Present, replaced (by which attachment) or removed (by whom, when, why) |
| Not on this box | Set after a restore or a return from an update left the row without its file |

“The same key with the same body” compares the arrival digest and every field of the query: subject, kind, title, document date and time taken. The stored image is not the body that was sent, so its own digest cannot be used. The same key with the same bytes and another subject, kind or title is a different body and is refused as one. A repeat of a key whose attachment was removed returns the removed row and stores nothing.

**Writing** goes in one order: receive into `incoming/`, check or make the image again, flush the result to disk, move it to its name, flush the directory, then commit the row with its journal entry. A crash can therefore leave a file with no row and never a row with no file. A removal goes the other way: commit the row, then delete the bytes.

**Strays.** At start the node empties `incoming/`. A file that no row names is kept for 7 days of trusted time and then deleted. The wait matters: a return from an update puts back an older store, and going forward again must still find the newer files. A file whose only rows say “removed” is deleted at once, which also finishes a removal that a crash cut short.

**Checking.** Once a day, in a check of its own and not in that of the node store, the node hashes part of the files, so that each is read at least every 30 days. A missing or changed file raises a Medium node alarm that names the attachment, and the page says “file damaged” or “file missing” in its place, never a blank. Rows marked “not on this box” are skipped: after a restore they are expected, and one alarm each would be a flood.

**Layout.** The directory layout, the bundle's file part and the floor plan images in the site directory belong to the set the one layout number names, so they are frozen from the first candidate of v0.12 and change only with a forward conversion ([data-and-service-patterns.md](data-and-service-patterns.md), “What the freeze covers”). A conversion moves files and never rewrites one.

## Sending a file

The API's door takes a change only as JSON of at most 64 KiB. The upload routes are the one exception, and it is a narrow one. A file that is neither an attachment nor a utility file, such as an import, a restore bundle or a release file, has its own rule and its own directory outside this store ([api-agent-interface.md](api-agent-interface.md), “How the node serves a request”):

- **One request, one file, as a raw body.** What it is for (subject, kind, title, document date, time taken) is in the query, bounded and checked like any input. The request log keeps the route and never the query ([logging.md](logging.md)).
- **The content type is `application/octet-stream`, and nothing else is accepted.** A browser lets no other site send that type without asking the node first, and the node grants that to nobody. A form or multipart body is always refused. The door's checks of Host, Origin and Sec-Fetch-Site stay as they are.
- **Content-Length is required** and a chunked body is refused, because space is reserved from the stated length. A longer body than stated is cut off.
- **A limit for each kind of file:** 8 MB for an image, 50 MB for a PDF, 64 MB for a controller file, and 32 MB for a utility file. An image sent as a document is held to the image limit: once the first bytes show an image, a stated length over 8 MB is refused and the rest is not read. Every other route keeps 64 KiB.
- **Everything that can be refused early is.** The session, the right, the subject, the length and the space are checked before the first byte of the body is read.
- **Time.** An upload ends after 10 minutes, and earlier when fewer than 256 KB arrive in any 30 seconds. So a sender who drips bytes holds nothing for long.
- **Number.** Two uploads at once for one person and eight for the node, and at most 60 items a minute for one person, the bound unsent input already has. Past that the answer is a typed “busy” with a time to try again.
- **Space** is reserved before the first byte: the stated length, plus 17 MB for an image, since the image made can be larger than the one sent. For a document that turns out to be an image, the 17 MB is reserved when its first bytes show it, or the upload is refused. Uploads stream to disk, never through memory.

The answer is the new attachment and is the same whether or not the node already held those bytes, so nobody can use an upload to ask what the node has.

**Attaching a file again.** A person may attach a document that one unit has to up to 50 other units in one act, without sending it again. The operation is ordinary JSON. It checks the right to read the source and the right to add on each target, and it is what keeps one manual on twelve units one file. It works for equipment documents only.

## Images

An upload is PNG, JPEG or WebP, at most 8 MB and 8,000 pixels a side: the floor plan limits, now shared. The type is told from the first bytes, never from a name or a header. The child process of [supervision-recovery.md](supervision-recovery.md) (“Untrusted heavy work”, AIO-544) gets the bytes and the type over a local connection and answers over the same one. It has no access to the data directory, since every Technician's phone can now reach it. It then:

1. reads the size from the header and refuses one over the limits before it decodes a pixel. The decoded picture may take at most 200 MB: 8,000 by 8,000 pixels in plain colour, about 7,000 by 7,000 with transparency, and half as many pixels where each has 16 bits a channel. Turning a picture needs a second copy, and both must fit the child's 512 MB;
2. decodes one still picture, as the type the node told it and no other (an animation is refused), and turns it upright, as the metadata says. Phones store the turn there, so dropping it first would leave photos on their side;
3. writes a new image: a JPEG as JPEG, a PNG as PNG, a WebP as JPEG, or as PNG where it is partly transparent. Nothing else is copied: no location, camera, time, embedded preview or colour profile. Colours can shift slightly for that;
4. writes a preview, a JPEG of at most 640 pixels on its longer side;
5. returns at most 16 MB for the image and 1 MB for the preview. More is refused.

The node treats the child's answer as hostile too: it checks the lengths, the type and the stated size against its own reading of the header before it keeps anything.

One image is made at a time and at most eight wait, so ten phones sending at once cannot fill the memory of a small box. The decoder is the `image` crate, a candidate: version 0.25.10 has the size and memory limits and the orientation read, and writes WebP only without loss, which is why a WebP photo becomes a JPEG. It is taken with `default-features = false` and only its PNG, JPEG and WebP parts.

**Previews.** A record with 20 photos would cost about 30 MB each time it is opened, over a plant room's signal. A list shows previews, about 60 KB each, and a tap opens the image. A preview is derived: it is in no bundle, it goes with its image, and a page whose preview is missing shows the image. Nothing is cached in the browser instead, because the phone keeps no building data (owner, 2026-12-19).

**On a phone** the page makes a photo smaller before it keeps or sends it: a JPEG of at most 4,096 pixels on its longer side. A phone's camera can exceed the node's limits, and the signal is slow. This is a courtesy; the node checks everything again. A photo waiting on a phone is an item of its own that belongs to the observation, reading or note it was taken for ([operator-workspace.md](operator-workspace.md), “Unsent input on a phone”). It is sent after that item, with the id the node answered. If the item is refused the photo stays with it, and if the person discards the item the photo goes too. A photo is evidence for people: it judges nothing, late or not, and may arrive over any session its sender may write from.

**Floor plans.** A floor plan's revision names its image by digest. That is the first of the two exceptions to rule 2 of the summary, since markers mean nothing without the picture they were placed on. A new image is a new revision with a new attachment, and the old one is marked replaced and stays with the earlier revisions. Markers keep their positions, as fractions of the image, and the page asks the person to check each one. The image the accepted revision names cannot be removed: a person first publishes one with another image, or retires the plan. An earlier one may be removed like any file, and the revisions that name it then show their markers on a blank plan that says so.

**The firm's logo** is the second exception. The site setting names it by attachment id, and an issued findings report names it by digest ([fault-detection.md](fault-detection.md)). A report without the picture still holds. The two limits in the table apply to the image the node made, and one over them is refused at the upload. A new logo marks the old one replaced and keeps its bytes, for the reports that name them. Any Administrator may remove one, with a reason and the usual trace, because it is not signed evidence. An agent never reads its bytes.

## Documents

A document is a PDF of at most 50 MB whose first bytes are the PDF signature, or an image under the rules above. The node never parses a PDF, in the child process or anywhere else, because nothing it does needs what is inside. A person may use a page of a PDF as a floor plan picture: their browser draws it in a sealed frame, only the picture is uploaded, and the PDF is neither sent nor stored ([operator-workspace.md](operator-workspace.md), “A page of a PDF as the picture”).

It is always sent as a download. The file name is built from the title: letters, digits, spaces, hyphens and underscores stay, everything else becomes an underscore, it is cut at 100 bytes, and the ending comes from the type the node recorded. Every file, images included, goes out with that recorded type, `nosniff`, a sandbox policy and `no-store`. The workspace never shows a stored document in its own pages, so a script inside it never runs in the node's origin. A person opens a PDF in their own reader, which the node cannot protect: the list says who added each document and when, and only a holder of the Equipment documents right adds one.

**Replacing** a document adds a new attachment and marks the old one replaced. The old one stays listed under it and can still be opened. A floor plan's image and the firm's logo are replaced the same way (“Images”). A photo on a record is never replaced.

**Equipment changes.** An attachment holds the unit's id, so a rename or a move changes nothing. A retired unit keeps its documents on its “removed” page. A replacement unit has a new id and starts with none; a person may attach the same files to it.

A record holds at most 20 photos and a unit at most 200 documents. Replaced documents count, since their files are still kept; removed ones do not.

## Controller files

A backup read from a controller is bytes from the field network, so it is hostile input, and it can hold the controller's passwords. A firmware or configuration file that a person writes to a controller, or reads from one, follows the same rules.

- **Who stores it.** The driver hands bounded bytes to the device action that asked, and that action stores them. `kelva-drivers` never calls `kelva-model`. A file a person brings to write to a device arrives through the upload route.
- **Bounds.** At most 64 MB a file. The newest three of each device and kind are kept: when a fourth is stored whole, the oldest one's bytes go and its row says “removed by the limit of three”. All controller files together take at most half of `files.max_size`; past that a new one is refused with its reason, so backups alone cannot fill the store.
- **At rest** each is encrypted as it arrives with a key of its own, and that key is a secret under the data key ([node-lifecycle-security.md](node-lifecycle-security.md)). A stolen disk gives nothing, and rotating the data key rewrites no file. The file is named by the digest of its encrypted bytes, so the daily check needs no key. The arrival digest is the one a person sees and the one checked before a restore to the device.
- **Out.** Only as an `application/octet-stream` download, under a name built from the device and the time. It is never shown, never parsed and in no handover package, and no sign-off covers it.
- **Removing one** needs Remove an attached file and also the right that reads it: Device restore for a backup, Engineering write for the rest. That holds for the person who added it too, since a backup may be the only way back for the controller.

## Removing a file

Every removal needs a reason.

| When | Who may remove it |
| --- | --- |
| Before a sign-off covers it | The person who added it, with the right they added it with. For anybody else's file, a holder of Remove an attached file (Engineer and up), with a fresh sign-in. A controller file has its own rule (“Controller files”), and only an Administrator removes the firm's logo |
| After a sign-off covers it, or an issued handover package lists it | Only an **owner administrator who is vouched for** ([configuration-identity.md](configuration-identity.md), “Outside parties and handover”), under Remove signed evidence, with a fresh sign-in. Anybody else gets `access_needs_owner_administrator`, and an owner administrator who is not vouched for `access_not_vouched_for`, which says what to do |

Decided (owner, 2026-12-21): evidence should stand, but a photo can show a person who had no say in it, and a site must be able to answer that. The firm that did the work must not be the one that decides, so an outside party is refused whatever their role. On a site that has no owner administrator yet, nobody can.

**Vouched for** closes the way round that. Before a site is owner-held, the integrator often does the first setup or makes the owner's first account, and may still know its password. Such an account, and any it makes or confirms, removes no signed evidence until someone with operating system rights on the box vouches for it.

**What a sign-off covers:** the records and files of the equipment it signs that the node received before it. A photo added later is covered by the next sign-off or by the package that lists it.

The bytes are deleted when no other attachment that is present or replaced names them. The row stays with its digest, and the page shows “photo removed”, by whom and why. A package's own digests do not change, so its page and any later check say “removed after sign-off”, never “missing”.

**What a removal does not reach.** A handover package is signed and never changed, so one already built keeps its photo, on the box and wherever it was downloaded. Backup bundles made before the removal keep it too, those at the archive target included, until they age out. The removal screen names those packages and the oldest such bundle, and says this before the person confirms.

Journal kinds: `attachment.added`, `attachment.replaced`, `attachment.removed`, each with the attachment, its record and the digest.

## Space

| | Edge | Industrial PC | Server |
| --- | --- | --- | --- |
| `files.max_size`, default | 2 GB | 10 GB | 50 GB |
| Photos that holds, at about 1.5 MB each | about 1,300 | about 6,600 | about 33,000 |

`files.max_size` is a box setting of the Supervision and resources group, from 256 MB to 4 times the default; its safer direction is higher, as for the log store. A change applies at once. Set below what is already stored, it refuses new files and deletes nothing. At 80% the node raises a Medium node alarm. At the limit, or when free space on the disk falls under 10% or 1 GB, whichever is larger, an upload is refused with its reason. That floor is above the log store's ([logging.md](logging.md)), so files stop first, then logs, and control last. The record still saves, and the page says that its photo did not. No photo or document is deleted to make room.

**A store that fills over years.** About 1,300 photos on an edge box may cover a building's first commissioning, and not ten years of visits. The node page lists what takes the space, by kind and by age, with the largest files and the replaced documents first, and an administrator has three ways out, in this order: remove documents that were replaced, raise the limit if the disk has room, or move to a larger disk. Nothing ages out by itself, because the oldest photos are the handover evidence.

**Writes.** A photo is written twice, as it arrives and as it is kept, so 100 photos cost about 0.35 GB of the day's writes. A busy commissioning day can use most of the edge class's 1 GB ([performance-budget.md](performance-budget.md)). That budget protects flash over years, so a few such days are accepted and the bytes are counted for this writer. A whole bundle of a full store adds 2 GB on the edge once in 30 days, about 0.07 GB a day.

## Backup and handover

- **Configuration bundle:** the rows, and only the floor plan images, so it stays small enough to take before each publish and update.
- **Full bundle:** every row with its digest, and the files. Writing every file into each scheduled bundle would pass the edge class's writes for the day, and a store at its largest would not fit the 10 GiB that bundles may take. A file never changes, so a scheduled full bundle carries only the files added since the last **whole** one, which it names by digest. A whole one is made every 30 days, and also when none is left or when the recipients of bundles have changed. Retention removes the bundles that build on a whole one before the whole one, which goes with the last of them ([configuration-identity.md](configuration-identity.md), “Bundle retention”). A bundle a person asks for is always whole. Where the file store's limit is more than a third of the size bundles may take, the settings page says so.
- **Restore** checks each file against its digest. When a scheduled bundle builds on a whole one, the restore asks for both, and goes on without the second if the person has lost it. A row whose file is in neither, and not on the disk, is marked “not on this box”. The restore's report counts them, and one Medium node alarm for the whole store stands with the count until the files come back or a holder of Restore and update accepts the loss, with a reason. Accepting ends the alarm and changes no row: each still says its file is not on this box. A return from an update does the same.
- **A restore never brings back what a person removed.** Where the node replaces a store it already has, it carries over which attachments were removed, as it does with the access the owner ended ([configuration-identity.md](configuration-identity.md), “Restore”). On a clean box there is no newer store to read, so the restore screen says that files removed after the bundle was made are back.
- **Handover package:** carries the photos of the records in it and the balancing contractor's report (owner, 2026-12-19). It lists every document on the equipment in scope by digest, and carries those too when the person building it asks for that, with the size shown first.
- **Site directory export** carries no attachments except floor plan images: it is configuration, and photos are evidence.
- **Nothing else leaves the box by itself.** The archive target takes sealed history and scheduled bundles, as the owner decided, and no attached file on its own. A photo reaches it only inside an encrypted full bundle.

Full bundles come with v0.5.2 (AIO-1159), each of them whole; attached files join them when the file store arrives at v0.7.1. Bundles that build on a whole one, the handover package and the archive target come at v0.12 or with their own notes. Before v0.5.2 no record has a copy but the box's.

## When things go wrong

| What happens | What the node does |
| --- | --- |
| An SVG, a HEIC, a truncated file, a header that claims a huge size, a file whose bytes are not its type | Refused with its reason; nothing left on disk |
| A form, a multipart body, a chunked body or one with no length | Refused at the door before the body is read |
| A sender drips one byte at a time | Cut off after 30 seconds; its space is given back |
| The child process crashes, stalls, runs out of memory or answers something odd | The same refusal; the node goes on; counted |
| The store is at its limit | The record saves, the photo is refused, the page says so, and an unsent photo stays on the phone |
| Power is lost during an upload | No row. The phone sends again with the same key |
| Power is lost during a removal | The row says removed; the bytes are deleted at the next start |
| The answer is lost after the row is saved | The same key and body return the first attachment |
| Two people add the same document | One file, two attachments; removing one leaves the other |
| A file on disk is changed or gone | A node alarm by name; the page says damaged or missing; nothing else stops |
| A person without the right opens the file's address | The ordinary refusal, which does not say whether the file exists |
| The files directory cannot be written | Uploads are refused and a node alarm raised; every record still saves |

## Constants and settings

`files.max_size` is the only setting. The other figures bound hostile input or keep evidence honest, so they are constants, listed in the settings register as fixed floors: the image limits and 200 MB decoded, the logo's 1,000 pixels and 512 KB, 640 pixels, 16 MB, 1 MB, 50 MB, 64 MB and a utility file's 32 MB, the upload's 10 minutes, 256 KB in 30 seconds, two and eight at once, eight waiting images, 20 photos, 200 documents and 50 units in one act, three controller files and half the store, 7 days for a stray, 30 days for the check and for a whole bundle, 80%, and the free-space floor. All are guesses until real sites use them.

## What each issue builds

| Part | Issue | Project | Milestone |
| --- | --- | --- | --- |
| The store, attachments, the upload route, images through the child process, the size limit, removal, the API operations | AIO-979 | Site model | v0.7.1 Commission |
| The photo on the checkout page, and photos as unsent input | AIO-254, AIO-935 | Web workspace | v0.7.1 Commission |
| Vouching for an owner administrator at the box, which Remove signed evidence reads | AIO-1011 | Node platform | v0.7.1 Commission |
| Controller backups, and firmware and configuration files, kept here | AIO-852, AIO-853 | Kelva drivers | v0.7.1 Commission |
| Documents on equipment: the PDF rules, versions, attaching one file to many units, and the list on the equipment page | AIO-980 | Site model | v0.8.1 Operate |
| Photos on notes | AIO-872 | Site model | v0.8.1 Operate |
| The firm's logo on this store | AIO-924 | Site services | v0.8.1 Operate |
| Floor plan images on this store | AIO-227 | Site model | v0.8.1 Operate |
| Files in the bundle and the restore | AIO-115 | Node platform | v0.12 First release |
| Photos and documents in the handover package | AIO-261 | Node platform | v0.12 First release |

## Options rejected

| Option | Why not |
| --- | --- |
| Files as rows in the node store | A write of megabytes holds the one write lock that an override needs (50 ms at most), and every configuration bundle would carry them |
| A directory per unit or per record | Renames and shared files would need moves and copies; a digest needs neither |
| Keeping the original beside the new image | The original holds the location and whatever else was hidden in it |
| A multipart upload, as a web form sends | Any site can make a browser send one without asking the node first |
| Copying each file to the archive target as it is stored | The owner allowed two pushes, sealed history and bundles. This would be a third, unencrypted, with photos of people and controllers' passwords in it, and out of reach of a removal |
| Showing stored PDFs inside the workspace | It needs a parser of hostile files in the page, or the browser's reader in the node's origin. A phone already has a reader. The sealed frame of the floor plan upload (AIO-1066) hands back one picture and is no document reader |
| Deleting the oldest photos when full | The oldest are the handover evidence |
| Never removing a signed photo | A site could not answer a person who asks for a picture of them to be deleted |

## What was not checked

- Nothing was built or run. The time to make an image of 8,000 by 8,000 pixels again on the edge class, the child's real memory use, and the size of a typical photo and preview are guesses. AIO-979 measures them.
- That a phone turns its own photo format into JPEG when the page asks for one, and how large a picture its browser can make smaller, are tried on real phones in AIO-254.
- How large controllers' backup files are in practice. 64 MB is a guess.
- What the law asks of a site about photos of people is not settled here. The removal rule only makes an answer possible.
