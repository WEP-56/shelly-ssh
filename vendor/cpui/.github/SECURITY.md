# Security

## Reporting a vulnerability

Please do not open a public issue for a security problem. Report it privately through GitHub:
on this repository's **Security** tab, choose **Report a vulnerability**. The report is visible
only to the maintainers.

Include the version or commit, the platform, and the steps or input that trigger the problem.
For a crash or memory error, a minimal program or file that reproduces it helps most.

## What counts

CPUI draws interfaces and reads input, fonts and images that may come from outside the
application. Problems worth reporting privately include:

- memory unsafety or undefined behavior reachable from safe use of the public API;
- crashes, hangs or unbounded memory use caused by a crafted font, image, text or clipboard
  content;
- the platform code (clipboard, file dialogs, input methods) doing something the application did
  not ask for.

Bugs without a security impact, such as wrong layout or drawing, belong in ordinary issues.

## Supported versions

Before 1.0, fixes go into the latest released version only.
