# Kelva design note: photos, documents and other attached files

Status: written 2026-12-21 from the owner's decision of that day to store photos at v0.7 and equipment documents at v0.8 (AIO-979, AIO-980). The rules and figures below are the design lead's calls, open to review. Design only: nothing here is built or measured.

## Summary

A technician's photo of a damper, a unit's manual and a floor plan are all files a person gives the node. Until now each was named in a note and none had a home. This note gives them one: the **file store**.

1. **One store, two parts.** The bytes are files in one directory, named by their SHA-256. An **attachment** (`at_`) is a row in the node store that says what a file is, which record it belongs to, who added it and when. The same manual on twelve units is twelve attachments and one file.
2. **The attachment names its record, never the other way round.** A record is complete without its photo, so a full disk or a lost signal can cost the photo and never the record.
3. **Images are made again, documents are never opened.** A photo is decoded and written as a new image in the limited child process, which leaves the location and the device details behind. A PDF is checked for its signature and size, kept as it came and only ever sent as a download.
4. **Files cannot hurt control.** The store has its own size limit and stops before the logs, history and journal do. It never deletes a file to make room.
5. **A removal leaves a trace.** The bytes go; the row, its digest and a journal entry stay.

## What goes in it

| File | Belongs to | Kinds of file | Who adds it | From |
| --- | --- | --- | --- | --- |
| Photo | A checkout run (`ck_`), a sensor check (`sk_`) | Image | A person who may record in that run or check | v0.7 (AIO-979) |
| Photo | A note | Image | The note's author | v0.7 store; notes at v0.8 (AIO-872) |
| Controller backup file | The device it was read from | As the device gave it | The device backup action, never an upload | v0.7 (AIO-852) |
| Floor plan image | A floor plan (`fp_`) | Image | Engineer | v0.8 (AIO-227) |
| Nameplate photo | Equipment (`eq_`) | Image | Technician and up, because the person at the unit takes it | v0.8 (AIO-980) |
| Manual, drawing, submittal, balancing report, other | Equipment | PDF or image | Engineer | v0.8 (AIO-980) |
| Balancing contractor's report | A commissioning job (`cj_`) | PDF or image | Engineer | v0.12, with the handover package (AIO-261) |

The list is closed: a new kind of record that takes files is a change to this table. There is no new right. Adding a file needs the right to write its record, reading one needs the right to read it, and each request checks that right again, so knowing an address or a digest opens nothing. One kind is stricter: a controller backup file can hold a controller's own passwords, so reading it needs the device restore right, and it is in no handover package. Agents and service tokens never add or remove a file, and in the first release no agent tool returns a file's bytes: an agent sees that a photo exists, by whom and when. Words inside a picture or a PDF are outside text, as untrusted as a device name.

Left out of the first release: video, HEIC and SVG images, office documents, search inside documents, text recognition, reading a nameplate into the model, thumbnails and links to outside document systems. Exports, bundles and sealed history are files the node writes itself and have homes of their own.

## The two parts

**The files** are at `/var/lib/kelva/files/<first two hex digits>/<digest>`, with no extension and no name from outside. Uploads land in `files/incoming/` first. `kelva-model` owns the directory and writes it from one place, so an upload and a removal of the same bytes cannot cross.

**The attachment** is a ledger record of the node store: it changes only by the transitions below and is never deleted.

| Field | Holds |
| --- | --- |
| `id`, subject | `at_`, and the record it belongs to, as an id or a parent id and ordinal |
| Kind, title, document date | The kind from the table above; the last two for documents only |
| Digest, media type, size | Of the stored bytes; an image's width and height too |
| Upload digest | Of the bytes as they arrived, which differ for an image |
| Who and when | The person, the session's origin, the time received and, where typed earlier, the time taken as the phone claimed it |
| Idempotency key | Scoped to the person, as for every call |
| State | Present, replaced (by which attachment) or removed (by whom, when, why) |

The upload digest is what “the same key with the same body” compares, because the stored image is not the body that was sent.

**Writing** goes in one order: receive into `incoming/`, check or make the image again, flush the result to disk, move it to its name, flush the directory, then commit the row with its journal entry. A crash can therefore leave a file with no row and never a row with no file.

**Strays.** At start the node empties `incoming/`. A file that no row names is kept for 7 days of trusted time and then deleted. The wait matters: a restore or a return from an update puts back an older store, and going forward again must still find the newer files. A file whose only rows say “removed” is deleted at once.

**Checking.** The daily store check hashes part of the files, so that each is read at least every 30 days. A missing or changed file raises a Medium node alarm that names the attachment, and the page says “file damaged” or “file missing” in its place, never a blank.

## Images

An upload is PNG, JPEG or WebP, at most 8 MB and 8,000 pixels a side: the floor plan limits, now shared. The type is told from the first bytes, never from the name or the header the sender gave. The child process of [supervision-recovery.md](supervision-recovery.md) (“Untrusted heavy work”, AIO-544) then:

1. reads the size from the header and refuses one over the limit before it decodes a pixel;
2. decodes one still picture (an animation is refused) and turns it upright, as the metadata says. Phones store the turn there, so dropping it first would leave photos on their side;
3. writes a new image: a JPEG as JPEG, a PNG as PNG, a WebP as JPEG, or as PNG where it is partly transparent. Nothing else is copied: no location, camera, time, embedded preview or colour profile. Colours can shift slightly for that;
4. returns at most 16 MB. More is refused.

One image is made at a time and at most eight wait. Past that the caller gets a typed “busy” with a time to try again, so ten phones sending at once cannot fill the memory of a small box. The decoder is the `image` crate, a candidate: version 0.25.10 has the size and memory limits and the orientation read, and writes WebP only without loss, which is why a WebP photo becomes a JPEG.

**On a phone** the page makes a photo smaller before it keeps or sends it: a JPEG of at most 4,096 pixels on its longer side. A phone's camera can exceed the node's limits, and a plant room's signal is slow. This is a courtesy; the node checks everything again. A photo waiting on a phone is an item of its own that belongs to the observation, reading or note it was taken for ([operator-workspace.md](operator-workspace.md), “Unsent input on a phone”). It is sent after that item, with the id the node answered. If the item is refused the photo stays with it, and if the person discards the item the photo goes too. A photo is evidence for people: it judges nothing, late or not, and may arrive over any session its sender may write from.

## Documents

A document is a PDF of at most 50 MB whose first bytes are the PDF signature, or an image under the rules above. The node never parses a PDF, in the child process or anywhere else, because nothing it does needs what is inside.

It is always sent as a download, under a file name the node builds from the cleaned title. Every file, images included, goes out with the type the node recorded, `nosniff`, a sandbox policy and `no-store`. The workspace never shows it in its own pages, so a script inside it never runs in the node's origin. A person opens it in their own reader, which the node cannot protect: the list says who added each document and when, and only an Engineer adds one.

**Replacing** a document adds a new attachment and marks the old one replaced. The old one stays listed under it and can still be opened. A photo on a record is never replaced.

**Equipment changes.** An attachment holds the unit's id, so a rename or a move changes nothing. A retired unit keeps its documents on its “removed” page. A replacement unit has a new id and starts with none; a person may attach the same files to it, which stores nothing twice.

A record holds at most 20 photos and a unit at most 200 documents.

## Removing a file

A removal needs a reason. The person who added a photo may remove it until its record is signed off; an Engineer may remove any file until then. The bytes are deleted when no other present attachment names them. The row stays with its digest, and the page shows “photo removed”, by whom and why.

After a sign-off covers the record, or an issued handover package lists the file, only an Administrator may remove it, with a fresh sign-in and a reason. Evidence should stand, but a photo can show a person who had no say in it, and a site must be able to answer that. The package's own digests do not change, so its page and any later check say “removed after sign-off”, never “missing”. The removal screen says what it cannot reach: a package already downloaded, a copy at the archive target and the backup bundles made before.

Journal kinds: `model.attachment.added`, `model.attachment.replaced`, `model.attachment.removed`, each with the attachment, its record and the digest.

## Space

| | Edge | Industrial PC | Server |
| --- | --- | --- | --- |
| `files.max_size`, default | 2 GB | 10 GB | 50 GB |
| Photos that holds, at about 1.5 MB each | about 1,300 | about 6,600 | about 33,000 |

`files.max_size` is a box setting of the Supervision and resources group, from 256 MB to 4 times the default; its safer direction is higher, as for the log store. Set below what is already stored, it refuses new files and deletes nothing. At 80% the node raises a Medium node alarm. At the limit, or when free space on the disk falls under 10% or 1 GB, whichever is larger, an upload is refused with its reason. That floor is above the log store's ([logging.md](logging.md)), so files stop first, then logs, and control last. The record still saves, and the page says that its photo did not. Nothing is deleted to make room. A person sees the largest files and the total on the node page.

Uploads stream to disk, never through memory, and are cut off past their limit, or when a sender stalls for 30 seconds. Each person may send at most 60 items a minute, the bound unsent input already has. Space is reserved from the stated length before the first byte is taken, so two uploads cannot both fit into the last of it.

A photo is written twice, as it arrives and as it is kept, so 100 photos cost about 0.35 GB of the day's writes. A busy commissioning day can use most of the edge class's 1 GB ([performance-budget.md](performance-budget.md)). That budget protects flash over years, so a few such days are accepted and the bytes are counted for this writer.

## Backup, archive and handover

- **Full bundle:** every present file, as with history samples. **Configuration bundle:** the rows, and only the floor plan images, so it stays small enough to take before each publish and update.
- **Restore** checks each file against its digest. After a configuration bundle some rows name files the box does not have. Files still on the disk are found by digest. Those copied to the archive target are fetched from it. The rest show “not in this backup” with their digest, and the restore's report counts them. A full bundle also brings back a file that was removed after it was made; the restore screen says so, because the older store cannot know.
- **Archive target:** where a site sets one, each file is copied there once and verified by digest, by the client that copies sealed history ([histories.md](histories.md)). It is never deleted from the box because of that.
- **Handover package:** carries the photos of the records in it and lists every document on the equipment in scope, by digest. The documents themselves go in when the person building the package asks for them, with the size shown first.
- **Site directory export** carries no attachments except floor plan images: it is configuration, and photos are evidence.

Bundles, the archive copy and the package are built at v0.12. Until then a photo has no copy but the box's, as with every other record on it.

## When things go wrong

| What happens | What the node does |
| --- | --- |
| An SVG, a HEIC, a truncated file, a header that claims a huge size, a file whose bytes are not its type | Refused with its reason; nothing left on disk |
| The child process crashes, stalls or runs out of memory | The same refusal; the node goes on; counted |
| The store is at its limit | The record saves, the photo is refused, the page says so, and an unsent photo stays on the phone |
| Power is lost during an upload | No row. The phone sends again with the same key |
| The answer is lost after the row is saved | The same key and body return the first attachment |
| Two people add the same file | One file, two attachments; removing one leaves the other |
| A file on disk is changed or gone | A node alarm by name; the page says damaged or missing; nothing else stops |
| A person without the right opens the file's address | The ordinary refusal, which does not say whether the file exists |
| The files directory cannot be written | Uploads are refused and a node alarm raised; every record still saves |

## Constants and settings

`files.max_size` is the only setting. The other figures bound hostile input or keep evidence honest, so they are constants, listed in the settings register as fixed floors: the image limits, 16 MB and 50 MB, eight waiting images, 20 photos and 200 documents, 7 days for a stray, 30 days for the check, 80%, the free-space floor and the 30-second stall. All are guesses until the first pilot.

## What each issue builds

| Part | Issue | Project | Milestone |
| --- | --- | --- | --- |
| The store, attachments, images through the child process, the size limit, removal, the API operations | AIO-979 | Site model | v0.7 Commission |
| The photo on the checkout page, and photos as unsent input | AIO-254, AIO-935 | Web workspace | v0.7 Commission |
| Controller backup files kept here | AIO-852 | Kelva drivers | v0.7 Commission |
| Documents on equipment: the PDF rules, versions, and the list on the equipment page | AIO-980 | Site model | v0.8 Operate |
| Floor plan images on this store | AIO-227 | Site model | v0.8 Operate |
| Files in the bundle and the restore | AIO-115 | Node platform | v0.12 First release |
| Files at the archive target | AIO-135 | Site services | v0.12 First release |
| Photos and documents in the handover package | AIO-261 | Node platform | v0.12 First release |

## Options rejected

| Option | Why not |
| --- | --- |
| Files as rows in the node store | A write of megabytes holds the one write lock that an override needs (50 ms at most), and every configuration bundle would carry them |
| A directory per unit or per record | Renames and shared files would need moves and copies; a digest needs neither |
| Keeping the original beside the new image | The original holds the location and whatever else was hidden in it |
| Showing PDFs inside the workspace | It needs a parser of hostile files in the page, or the browser's reader in the node's origin. A phone already has a reader |
| Deleting the oldest photos when full | The oldest are the handover evidence |
| Never removing a signed photo | A site could not answer a person who asks for a picture of them to be deleted |

## What was not checked

- Nothing was built or run. The time to make an image of 8,000 by 8,000 pixels again on the edge class, and the size of a typical photo after it, are guesses.
- The child process's default of 512 MB should hold one image: 8,000 by 8,000 at 4 bytes a pixel is 256 MB. AIO-979 measures it.
- That a phone turns its own photo format into JPEG when the page asks for one, and how large a picture its browser can make smaller, are tried on real phones in AIO-254.
- What the law asks of a site about photos of people is not settled here. The removal rule only makes an answer possible.
