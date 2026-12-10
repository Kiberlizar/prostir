# Security

## Reporting a problem

Report a security problem privately, through
[GitHub's private vulnerability reporting](https://github.com/prostir-app/prostir/security/advisories/new),
not in a public issue, pull request or discussion. Only the maintainers see the report.

Say what an attacker can do, from where (the same network, a USB cable, a program on the
PC), and how to reproduce it. A proof of concept against your own devices is welcome;
please do not test against other people's.

We answer as soon as we can, usually within a week, agree with you on a fix and a date to
publish, and credit you in the advisory unless you would rather not be named.

## What counts

Prostir sends your screens and your input between a PC and a headset, so we treat as a
security problem anything that lets someone:

- see or change what is sent between a paired PC and headset;
- pair, connect or send input without the person at the PC agreeing;
- run code or read files on the PC or the headset through Prostir;
- learn more on the network than [PROTOCOL.md](PROTOCOL.md#9-security-considerations) says
  an observer learns.

Known limits are listed under "Residual risks" in
[PROTOCOL.md, section 9](PROTOCOL.md#9-security-considerations), each with its issue. A new
way to reach one of them, or a worse effect than written there, is still worth a report.

## Supported versions

Fixes go into the next release and into the development branch. Older releases do not get
separate fixes: update to the latest one.
