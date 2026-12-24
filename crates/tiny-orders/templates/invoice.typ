// The PDF of invoices (ADR 42) and quotes (ADR 64). Every text comes ready from Rust in
// data.json; this file only lays it out. German, A4, DIN 5008-like:
// sender line and address where a window envelope shows them.
#let d = json("data.json")
#let muted = luma(95)
#let rule = luma(175)

#set document(title: d.title, author: d.seller.at(0, default: ""))
#set text(font: "Libertinus Serif", size: 10pt, lang: "de")
#set par(justify: false, leading: 0.6em)
#set page(
  paper: "a4",
  margin: (top: 20mm, bottom: 40mm, left: 25mm, right: 20mm),
  footer: context [
    #set text(size: 7.5pt, fill: muted)
    #line(length: 100%, stroke: 0.4pt + rule)
    #v(1mm)
    #grid(
      // The last column (bank, or the legal footer) takes what's left.
      columns: (auto,) * (d.footer.len() - 1) + (1fr,),
      column-gutter: 7mm,
      ..d.footer.map(col => col.join("\n")),
    )
    #v(1mm)
    #align(right)[#d.labels.page #counter(page).display() #d.labels.of #counter(page).final().first()]
  ],
)

// The e-invoice inside the PDF (ZUGFeRD, profile XRECHNUNG); not on quotes.
#if d.xml_name != none {
  pdf.attach(
    d.xml_name,
    relationship: "alternative",
    mime-type: "text/xml",
    description: "XRechnung (EN 16931)",
  )
}

// The seller: name, with the org logo before it when there is one
// (plan settings.md, step 6). Both in a block of the name's own height
// and gap, so the address stays where window envelopes show it.
#if d.logo == none {
  align(right, text(size: 15pt, weight: "bold", d.seller.join("\n")))
  v(17mm)
} else {
  block(height: 23mm, width: 100%, align(right + top, grid(
    columns: (auto, auto),
    column-gutter: 4mm,
    align: horizon,
    image(d.logo, height: 12mm, alt: d.seller.at(0, default: "")),
    text(size: 15pt, weight: "bold", d.seller.join("\n")),
  )))
}

#grid(
  columns: (1fr, 76mm),
  column-gutter: 8mm,
  [
    #text(size: 7.5pt, fill: muted, d.sender_line)
    #v(2.5mm)
    #d.buyer.join("\n")
  ],
  grid(
    columns: (auto, 1fr),
    column-gutter: 4mm,
    row-gutter: 2.2mm,
    ..d.facts.map(((k, v)) => (text(fill: muted, k), align(right, box(v)))).flatten(),
  ),
)

#v(16mm)
#text(size: 14pt, weight: "bold", d.title)
#if d.subtitle != "" {
  block(above: 3mm, text(size: 11pt, weight: "bold", d.subtitle))
}
#v(3mm)
#if d.intro != "" {
  par(d.intro)
  v(3mm)
}

#table(
  columns: (auto, 1fr, auto, auto, auto, auto, auto),
  stroke: none,
  inset: (x: 4pt, y: 5pt),
  align: (col, row) => if col in (1, 3) { left } else { right },
  table.hline(stroke: 0.6pt),
  table.header(
    ..("pos", "text", "qty", "unit", "price", "tax", "net").map(k => text(weight: "bold", d.labels.at(k))),
  ),
  table.hline(stroke: 0.4pt + rule),
  ..d.lines.map(l => (l.pos, l.text, l.qty, l.unit, l.price, l.tax, l.net)).flatten(),
  table.hline(stroke: 0.6pt),
)

#align(right, table(
  columns: (auto, 34mm),
  stroke: none,
  inset: (x: 4pt, y: 4pt),
  align: right,
  ..d.totals.flatten(),
  table.hline(stroke: 0.6pt),
  text(weight: "bold", d.gross.at(0)), text(weight: "bold", d.gross.at(1)),
))

#v(8mm)
#for n in d.notes {
  par(n)
}
#par(d.closing)
