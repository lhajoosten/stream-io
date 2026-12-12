# Stream I/O security policy

**Keep suspected vulnerabilities private.** Do not open a public issue or
pull request, post a comment or share a link to a reproduction.

## Reporting privately

Open the [repository’s Security tab](https://github.com/lhajoosten/stream-io/security).
If **Report a vulnerability** is available, use it to submit a private report
to the maintainers. If the button is missing, keep the details offline and
check this policy again later. There is no confirmed alternative channel.

## Supported revisions

Stream I/O is in development. Security fixes target the current `main`
branch. Older revisions and preview builds have no separate maintenance
branches. If you found an issue on an older build, include its release or
commit in your report. You do not need to repeat an unsafe test.

## What to include

- Name the affected component and revision, the operating system and whether
  the issue occurred in device pairing, a Windows session or the optional
  account service.
- Describe the access needed, what you expected, what happened and who
  could be affected.
- Give the shortest safe steps to reproduce the problem with synthetic
  data on systems you have permission to test. Stop if a step could expose
  someone’s data or disrupt a live session.

Even in a private report, omit credentials, pairing material, private
addresses and unredacted logs or captures. Use placeholders and short,
sanitized excerpts.

## Coordinated disclosure

Use the private report to discuss impact, confirm a fix or workaround and
agree with the maintainers on when to publish details. Give affected users
time to update before sharing a reproduction.
