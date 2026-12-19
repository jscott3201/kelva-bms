# Security policy

Kelva is being built to command equipment in buildings, so a security fault can become a physical
one. Please report it in private.

## Report a vulnerability

Open a private report with
[**Report a vulnerability**](https://github.com/jscott3201/kelva/security/advisories/new) on the
repository's Security tab. Only you and the maintainers can see it. Do not open a public issue or
pull request for it.

Say what you can of these:

- what someone could do with it, above all if it lets a command reach equipment;
- the version or commit, and how it was set up;
- the steps or a small program that show it;
- whether anyone else knows.

Use a test setup of your own, such as the simulated controller in `bench/`. Never try anything on a
building or a network without its owner's permission. Leave real passwords, keys and site data out of
the report.

## What happens next

1. You get an answer within 48 hours that the report has arrived.
2. The maintainers check it, tell you what they found, and agree with you when it becomes public.
3. The fix ships, and a GitHub security advisory names the affected versions. It credits you, unless
   you ask it not to.

## Versions that get fixes

| Version | Fixes |
| --- | --- |
| `development` branch | Yes |
| Latest release | Yes, as a patch release. There is no release yet |
| Older releases | No. Until 1.0, update to the latest |

## What matters most

- A command that reaches equipment without the permission, limit or record it must have.
- A stop switch that does not stop, or a write that does not end when it should.
- Anything a device on the field network can send that crashes the node, uses up its memory, or is
  taken for a command.
- A way past sign-in, or an account or agent that can do more than it was granted.
- A password, key or token that shows up in a log, an answer or an export.
- An update or a dependency that was tampered with.

BACnet/IP itself has no sign-in: anyone on that network can write to its controllers, with or without
Kelva. That is a known limit of the protocol, not a fault in Kelva.

A fault in a project that Kelva builds on belongs in that project's own report:
[Open Control Engine](https://github.com/jscott3201/open-control-engine/security),
[Open Control Library](https://github.com/jscott3201/open-control-library/security) or
[rusty-bacnet](https://github.com/jscott3201/rusty-bacnet/security). If you are not sure whose it is,
report it here.
