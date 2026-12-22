# 0004: Read HTML as a stream of tags

**Status:** accepted, 2026-12-21

## Context

Web pages, EPUB chapters and HTML embedded in Markdown all need the same thing: the readable text, with
its headings and footnotes. The usual way is to build a document tree and search it. That has two
problems here:

- EPUB chapters are XHTML, where `<script src="x"/>` is complete. HTML rules ignore the slash, so a
  browser-style parser treats the rest of the chapter as part of the script.
- A tree costs memory for every element, and a file made of a million nested tags makes building it very
  slow. Files come from strangers, so that has to be safe.

## Decision

Use only the tokenizer from `html5ever`, the parser of the Servo browser engine. It handles entities,
comments and broken markup. Our code follows the tags as they come and collects text. To find where an
element ends, it counts tags of the same name.

## Consequences

- One small reader serves three formats, and time grows in step with file size.
- Self-closing tags keep their XHTML meaning in ordinary web pages too, where browsers would ignore the
  slash. For extracting text that is the safer mistake.
- Anything that needs CSS, such as text hidden by a class, can't be recognized.
