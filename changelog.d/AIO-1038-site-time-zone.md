---
section: Added
---
- The node file can name the site's time zone with `time_zone` in the table `[site]`, by its IANA name. Without it the
  site has UTC, never the zone that the machine is set to. The node takes the rules from the operating system or from
  its own copy, whichever is newer, and says in the log and in the journal (`node.zone_data.changed`) which copy and
  which release count. `kelva-node --check` reads the zone files of the machine on which it runs, so run it on the
  machine that the node is for (AIO-1038).
