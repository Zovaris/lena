# Glossary

- **Plain row**: one screen row as the terminal thread hands it to the UI: text, color spans, background fills and pinned wide cells. It is `Send`; the UI turns it into a `rune::GridRow`.
- **Terminal thread**: the thread that owns the libghostty-vt terminal (`!Send`), parses PTY output, encodes keys and publishes plain rows.
