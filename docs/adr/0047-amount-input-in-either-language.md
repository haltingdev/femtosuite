# 47. Amounts typed in either language's notation

- Status: accepted
- Date: 2026-12-20
- Extends: [ADR 30](0030-internationalization.md)
- Note: From the UI backlog.

## Context

Amount fields (deal values, invoice prices) went through
`tiny_core::money::parse_decimal`, which took `12`, `12.5` or `12,50`
and rejected every grouping, so `1.234,56`, as Germans write it, was an
error. tiny-time's pay amounts already read `3.200,00` with its own
looser parser.

## Decision

`parse_decimal` reads both notations with one rule that needs no
locale:
- a separator followed by one or two final digits is the decimal
  separator;
- amounts have at most two decimals, so three digits after the only
  separator are a thousands group: `1.234` and `1,234` are both 1234;
- every other separator groups thousands: all the same character, not
  the decimal one, with groups of exactly three digits after a first
  group of one to three;
- spaces (also narrow and non-breaking ones) are ignored.

Anything else (`1.2.3`, `1.234.5`, `12.`, `.5`, currency symbols) is
still rejected with `amount-invalid`, whose example now shows grouping.

## Considered

- **Parsing by the page's language**: it breaks when someone types the
  other notation, and money must not be guessed.

## Consequences

- `1.234,56`, `1,234.56`, `1 234,56` and `1234,56` all mean the same.
- Quantities with three decimals (invoice lines, milli units) keep
  their own parser: there `1.234` really is ambiguous.
- tiny-time's `parse_amount` lives in a contract crate without
  tiny-core and keeps its own copy; it reads the same notations.
