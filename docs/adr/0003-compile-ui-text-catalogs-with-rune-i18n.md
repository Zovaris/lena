# 0003 · Compile the UI text catalogs with rune-i18n

- Status: accepted
- Date: 2026-12-18

## Context and Problem Statement

The chrome's text has to come in more than one language (English and Spanish first), switch live
from the settings, and cost nothing measurable in a UI that draws at 120 Hz. Contributors should
be able to add a language by editing one file per locale.

## Considered Options

- `rune-i18n`, Rune's own catalogs: flat JSON per locale, generated into static tables by a build
  script, keys checked at compile time, CLDR plurals, `{{name}}` placeholders, and macOS's
  preferred languages — chosen.
- Fluent (`fluent-bundle` + `.ftl` files): richer grammar, but parsed at launch, looked up by
  string and formatted into a `String` on every call, with its own locale negotiation to wire up.
- A hand-written `key = value` map behind a macro: light, but plurals, placeholders, fallback and
  the system language would all be ours to write and test.

## Decision Outcome

Chosen option: "rune-i18n", because a static string costs an array index and no allocation, a
missing English key fails the build, and the framework already reads the system's languages and
plural rules. The catalogs are `app/locales/app/<id>.json`; see [Translating](../i18n.md).
