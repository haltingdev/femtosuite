# 53. The suite's public name: FemtoSuite

- Status: accepted
- Date: 2026-12-22 (proposed 2026-12-21)
- Note: The name is decided; nothing is renamed yet.

## Context

"tiny" is the working name. As a public name it is crowded: Tiny
Technologies (TinyMCE) claims "Tiny" as a registered trademark, Olist
Tiny is an ERP for small companies in Brazil, TinySuite (tinysuite.dev)
is a set of open-source AI tools, and tinysuite.com, .de, .app and .dev
are taken.

## Decision

**FemtoSuite**, with the apps as `femto-crm`, `femto-wiki` and so on.
A check of domains, GitHub and a web search on 2026-12-21 found no
product with that name.

Always the full name, not "Femto" alone: femtoAI (chips and AI) and
Femto Apps (small web services on GitHub) exist, and the `femto` crate
is taken.

## Considered

| Name | Why not |
| --- | --- |
| Winzig | sounds negative |
| Rundlauf | the runner-up: positive, rundlauf.app was free, rundlauf.de taken |
| NanoSuite | several products use it; .de and .app taken |
| MicroSuite | close to Microsoft; .de taken |
| AttoSuite | Atto is a time tracker for small businesses |
| Handlich | handly (Berlin) sells quotes and invoices software for trades |
| Kladde | taken by a tool for trades; Kladder is an app for the self-employed |
| Fewhands, Smallcrew | .app and .de were free; not pursued |

## Consequences

- No trademark check has been done. It has to happen before the name is
  used in public (DPMA and EUIPO, classes 9 and 42).
- Code, docs and packages keep `tiny` until the rename has an agreed
  plan.
- The rename touches more than text: crate and image names, `TINY_*`
  variables, cookies, database and volume names, and running instances
  need a migration path.
