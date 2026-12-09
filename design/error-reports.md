# Error reports

Status: the design is agreed; reports after 0.2.0 (#306). In 0.2.0 only "Copy report", "Copy report for AI", "Save log" and an issue template (#211, #210, #233). The privacy policy is updated together with the reports.

## Goal
The person can anonymously send an error message together with the log.

## Decided
- In 0.2.0: "Save log" in the headset with the previous session; "Copy report" in diagnostics; an issue template for testers; the button "Copy report for AI": the log without personal data (cleaning as below) and a ready request so that the person pastes it into any AI chat in a browser and gets the issue text by the project's template.
- Only with consent: the button "Report a problem" (the PC settings window and the headset menu) and after a crash the question "Send a report?"; the person sees exactly what will go and can remove lines. Nothing is sent by itself; a switch "Never ask".
- The log is cleaned on the device before it is shown to the person: IP and MAC, PC and user names, paths with the home folder, window and program names, serial numbers, keys, pairing identifiers. What remains: version, system, compositor, graphics card, encoder, errors. The cleaning is checked by a test on real logs.
- Path: app → HTTPS POST to a Cloudflare Worker (size and rate limits per address, deduplication by crash signature, IP addresses are not stored) → a file in R2 with a retention of 90 days and a message to the maintainers with a short signature and a link.
- The privacy policy (needed by the store and SignPath) and the site page about reports are written together with the reports; while there are no reports, the policy and the site do not mention them. The macOS probe already sent reports with consent through a temporary channel (`macos.md`); the same for the Windows probe.
