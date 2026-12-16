# 0000 · Record architecture decisions

- Status: accepted
- Date: 2026-12-15

## Context and Problem Statement

Some choices in this project are hard to reverse and look surprising without their context, such as the UI framework and the terminal emulation library. We need a place to keep why they were made.

## Decision Outcome

Chosen option: "Architecture Decision Records in `docs/adr/`", because they live next to the code and change in the same PR. Format: lean MADR. An accepted ADR is never rewritten; a changed decision is a new ADR that supersedes it.
