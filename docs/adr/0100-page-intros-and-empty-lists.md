# 100. Page intros and empty lists: one look, whole sentences, a way on

- Status: accepted
- Date: 2026-12-27
- Extends: [ADR 29](0029-shared-ui-accessibility-and-panels.md) (panels),
  [ADR 30](0030-internationalization.md) (texts)

## Context

Every app had its own classes, gaps and text sizes for the sentence at
the top of a page and for a list with nothing in it. In tiny-orders five
empty lists stood on the bare page, indented against the title. Some
sentences were glued together from up to ten translated fragments around
links, and one told people to go to the page they were already on.

## Decision

Layout:

- **The intro stands right under the title**, as
  `<p class="suite-intro">`: one size, one colour, closer to the title
  than to the panel below. No utility classes for its margins.
- **An empty list is always inside a panel**, as
  `<p class="suite-empty">` in a `.suite-panel`. A list that has no panel
  of its own gets one while it is empty. In a table, the row uses the
  same muted colour (`.time-empty`).
- **A hint inside a panel keeps its distance from the panel head**, and
  an empty text below it adds no second gap.
- **Help text runs as wide as the panel or form around it**
  (2026-12-28). It used to stop after about 60 characters, for a short
  line length. On a desktop that left the text bunched up on the left
  half, above panels and lists that use the whole width. A form that is
  narrow itself still limits the text in it, and long documents such as
  wiki pages keep their narrower column.
- **The sections named at the top of a settings page are links and look
  like links**, underlined and in the link colour (2026-12-28). They are
  not tabs: all sections stand on the page, and nothing is switched.
- **Links to further settings are a list in a panel** (`.suite-links`),
  each with one sentence below it.

Texts, in every language:

- **Whole sentences that explain**, also when that makes them longer. No
  fragments, no chains of dashes or colons, no arrows.
- **One message per text.** A sentence is never assembled from
  fragments around a link or a code word, because word order differs
  between languages. The link follows as a message of its own that says
  where it leads ("Go to the orders").
- **The words of the person who reads.** API paths, field names and
  words such as "upsert" belong to the form or the record where someone
  needs them, not to the intro.
- **An empty list says that it is empty, and how something gets there.**
  It offers only what this person may do and what is switched on
  (ADR 97), and never points to the page it stands on.
- **Nothing is said twice.** If the intro explains how to start, the
  empty text stays short. A missing setup is part of the empty text, not
  a warning above it as well.
- **"Nothing yet" and "nothing matches" are different texts.** A filter
  or a view without results doesn't say that there is nothing at all.

## Consequences

- New pages use the two classes and need no styles of their own.
- No test enforces this; reviews look at each page once without data,
  at desktop and phone size.
- Detail pages still have short empty texts such as "No linked tasks."
  They are correct, and change when someone works on the page anyway.
